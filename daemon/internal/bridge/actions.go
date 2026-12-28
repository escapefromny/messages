package bridge

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"strings"
	"time"

	"github.com/google/uuid"

	"github.com/escapefromny/messages/daemon/internal/api"
	"github.com/escapefromny/messages/daemon/internal/linkpreview"
	"go.mau.fi/mautrix-gmessages/pkg/libgm/gmproto"
)

// SendMessageResult is the normalized response returned when sending a text message.
type SendMessageResult struct {
	TmpID  string `json:"tmp_id"`
	Status string `json:"status"`
}

func (b *Bridge) TakeoverSession(ctx context.Context) error {
	cli, err := b.requireClient()
	if err != nil {
		return err
	}
	if err := cli.SetActiveSession(ctx); err != nil {
		return err
	}
	b.setState(StateConnected, "")
	return nil
}

func (b *Bridge) ListConversations(ctx context.Context, count int64) ([]api.Conversation, error) {
	cli, err := b.requireClient()
	if err != nil {
		return nil, err
	}
	if count <= 0 || count > 200 {
		count = 50
	}
	resp, err := cli.ListConversations(ctx, &gmproto.ListConversationsRequest{
		Count:  count,
		Folder: gmproto.ListConversationsRequest_INBOX,
	})
	if err != nil {
		return nil, err
	}
	raw := resp.GetConversations()
	out := make([]api.Conversation, 0, len(raw))
	for _, c := range raw {
		if c == nil {
			continue
		}
		b.recordSIM(c.GetSimCard())
		mapped := api.MapConversation(c)
		b.persistConversation(mapped)
		out = append(out, mapped)
	}
	return out, nil
}

func (b *Bridge) FetchMessages(ctx context.Context, convID string, count int64) ([]api.Message, error) {
	cli, err := b.requireClient()
	if err != nil {
		return nil, err
	}
	if count <= 0 || count > 200 {
		count = 50
	}
	resp, err := cli.FetchMessages(ctx, convID, count, nil)
	if err != nil {
		return nil, err
	}
	raw := resp.GetMessages()
	out := make([]api.Message, 0, len(raw))
	for _, m := range raw {
		if m == nil {
			continue
		}
		b.cacheMediaFromMessage(m)
		mapped := api.MapMessage(m)
		b.cacheLinkPreviewImage(ctx, &mapped)
		b.persistMessage(mapped)
		out = append(out, mapped)
	}
	return out, nil
}

func (b *Bridge) SendTextMessage(ctx context.Context, convID, text, replyToID string) (SendMessageResult, error) {
	cli, err := b.requireClient()
	if err != nil {
		return SendMessageResult{}, err
	}
	conv, err := cli.GetConversation(ctx, convID)
	if err != nil {
		return SendMessageResult{}, fmt.Errorf("load conversation: %w", err)
	}
	b.recordSIM(conv.GetSimCard())
	outgoingID := conv.GetDefaultOutgoingID()
	if outgoingID == "" {
		for _, p := range conv.GetParticipants() {
			if p.GetIsMe() {
				outgoingID = p.GetID().GetParticipantID()
				break
			}
		}
	}
	simPayload := conv.GetSimCard().GetSIMData().GetSIMPayload()
	if simPayload == nil {
		simPayload = b.simPayloadFor(outgoingID)
	}
	tmpID := uuid.NewString()
	req := &gmproto.SendMessageRequest{
		ConversationID: convID,
		TmpID:          tmpID,
		SIMPayload:     simPayload,
		MessagePayload: &gmproto.MessagePayload{
			TmpID:          tmpID,
			TmpID2:         tmpID,
			ConversationID: convID,
			ParticipantID:  outgoingID,
			MessageInfo: []*gmproto.MessageInfo{{
				Data: &gmproto.MessageInfo_MessageContent{
					MessageContent: &gmproto.MessageContent{Content: text},
				},
			}},
		},
	}
	if replyToID != "" {
		req.Reply = &gmproto.ReplyPayload{MessageID: replyToID}
	}
	resp, err := cli.SendMessage(ctx, req)
	if err != nil {
		b.log.Error().
			Err(err).
			Str("conv_id", convID).
			Str("outgoing_id", outgoingID).
			Bool("has_sim", simPayload != nil).
			Int32("sim_number", simPayload.GetSIMNumber()).
			Msg("SendMessage failed")
		return SendMessageResult{}, err
	}
	b.log.Info().
		Str("conv_id", convID).
		Str("outgoing_id", outgoingID).
		Bool("has_sim", simPayload != nil).
		Int32("sim_number", simPayload.GetSIMNumber()).
		Str("status", resp.GetStatus().String()).
		Str("tmp_id", tmpID).
		Msg("SendMessage response")
	if resp.GetStatus() == gmproto.SendMessageResponse_FAILURE_3 || resp.GetStatus() == gmproto.SendMessageResponse_FAILURE_2 {
		_, _ = cli.GetConversationType(ctx, convID)
		select {
		case <-ctx.Done():
			return SendMessageResult{}, ctx.Err()
		case <-time.After(1500 * time.Millisecond):
		}
		retryTmpID := uuid.NewString()
		req.TmpID = retryTmpID
		req.ForceRCS = conv.GetType() == gmproto.ConversationType_RCS
		req.MessagePayload.TmpID = retryTmpID
		req.MessagePayload.TmpID2 = retryTmpID
		req.MessagePayload.MessagePayloadContent = &gmproto.MessagePayloadContent{
			MessageContent: &gmproto.MessageContent{Content: text},
		}
		resp, err = cli.SendMessage(ctx, req)
		if err != nil {
			b.log.Error().Err(err).Str("conv_id", convID).Msg("SendMessage retry failed")
			return SendMessageResult{}, err
		}
		tmpID = retryTmpID
		b.log.Info().
			Str("conv_id", convID).
			Bool("force_rcs", req.ForceRCS).
			Str("status", resp.GetStatus().String()).
			Str("tmp_id", tmpID).
			Msg("SendMessage retry response")
	}
	if resp.GetStatus() != gmproto.SendMessageResponse_SUCCESS {
		return SendMessageResult{TmpID: tmpID, Status: resp.GetStatus().String()}, fmt.Errorf("phone rejected message: %s", resp.GetStatus().String())
	}
	return SendMessageResult{
		TmpID:  tmpID,
		Status: resp.GetStatus().String(),
	}, nil
}

func (b *Bridge) DeleteMessage(ctx context.Context, messageID string) error {
	cli, err := b.requireClient()
	if err != nil {
		return err
	}
	if _, err := cli.DeleteMessage(ctx, messageID); err != nil {
		return err
	}
	if b.db != nil {
		if err := b.db.DeleteMessage(messageID); err != nil {
			b.log.Error().Err(err).Str("message_id", messageID).Msg("failed to delete message from cache")
		}
	}
	b.publish("message_deleted", map[string]string{"id": messageID})
	return nil
}

func (b *Bridge) SendReaction(ctx context.Context, messageID, emoji string, remove bool) error {
	cli, err := b.requireClient()
	if err != nil {
		return err
	}
	action := gmproto.SendReactionRequest_ADD
	if remove {
		action = gmproto.SendReactionRequest_REMOVE
	}
	req := &gmproto.SendReactionRequest{
		MessageID: messageID,
		ReactionData: &gmproto.ReactionData{
			Unicode: emoji,
		},
		Action: action,
	}
	_, err = cli.SendReaction(ctx, req)
	return err
}

func (b *Bridge) MarkRead(ctx context.Context, convID, messageID string) error {
	cli, err := b.requireClient()
	if err != nil {
		return err
	}
	return cli.MarkRead(ctx, convID, messageID)
}

func (b *Bridge) GetMedia(ctx context.Context, mediaID string) (string, string, []byte, error) {
	if mediaID == "" {
		return "", "", nil, os.ErrNotExist
	}
	if b.db != nil {
		entry, data, err := b.db.GetMedia(mediaID)
		if err == nil {
			mimeType, data := normalizeMedia(ctx, entry.MimeType, data)
			return mimeType, entry.FileName, data, nil
		}
		if !errors.Is(err, os.ErrNotExist) {
			return "", "", nil, err
		}
	}

	b.mu.RLock()
	meta, ok := b.mediaKeys[mediaID]
	b.mu.RUnlock()
	if !ok || len(meta.key) == 0 {
		return "", "", nil, os.ErrNotExist
	}

	cli, err := b.requireClient()
	if err != nil {
		return "", "", nil, err
	}
	reader, err := cli.DownloadMedia(ctx, mediaID, meta.key)
	if err != nil {
		return "", "", nil, fmt.Errorf("download media: %w", err)
	}
	defer reader.Close()

	data, err := io.ReadAll(reader)
	if err != nil {
		return "", "", nil, fmt.Errorf("read media stream: %w", err)
	}
	mimeType := meta.mimeType
	if mimeType == "" {
		mimeType = "application/octet-stream"
	}
	mimeType, data = normalizeMedia(ctx, meta.mimeType, data)
	if b.db != nil {
		if err := b.db.SaveMedia(mediaID, mimeType, meta.fileName, data); err != nil {
			b.log.Error().Err(err).Str("media_id", mediaID).Msg("failed to cache downloaded media")
		}
	}
	return mimeType, meta.fileName, data, nil
}

func (b *Bridge) GetLinkPreview(ctx context.Context, rawURL string) (api.LinkPreview, error) {
	if b.db != nil {
		if raw, err := b.db.GetLinkPreview(rawURL); err == nil {
			var cached api.LinkPreview
			if json.Unmarshal(raw, &cached) == nil {
				return cached, nil
			}
		}
	}
	var saver linkpreview.ImageSaver
	if b.db != nil {
		saver = func(mediaID, mimeType string, data []byte) error {
			return b.db.SaveMedia(mediaID, mimeType, "", data)
		}
	}
	preview, err := linkpreview.Fetch(ctx, rawURL, saver)
	if err != nil {
		return api.LinkPreview{}, err
	}
	if b.db != nil {
		if data, err := json.Marshal(preview); err == nil {
			_ = b.db.SaveLinkPreview(rawURL, data)
		}
	}
	return preview, nil
}

func (b *Bridge) cacheLinkPreviewImage(ctx context.Context, m *api.Message) {
	if m == nil || m.LinkPreview == nil || b.db == nil {
		return
	}
	rawImg := m.LinkPreview.ImageURL
	if rawImg == "" || strings.HasPrefix(rawImg, "/v1/media/") {
		return
	}
	if !strings.HasPrefix(rawImg, "http://") && !strings.HasPrefix(rawImg, "https://") {
		m.LinkPreview.ImageURL = ""
		return
	}
	saver := func(mediaID, mimeType string, data []byte) error {
		return b.db.SaveMedia(mediaID, mimeType, "", data)
	}
	localURL, err := linkpreview.FetchAndCacheImage(ctx, rawImg, saver)
	if err != nil {
		m.LinkPreview.ImageURL = ""
		return
	}
	m.LinkPreview.ImageURL = localURL
}

func (b *Bridge) persistConversation(c api.Conversation) {
	if b.db == nil || c.ID == "" {
		return
	}
	data, err := json.Marshal(c)
	if err != nil {
		b.log.Error().Err(err).Str("conversation_id", c.ID).Msg("failed to marshal conversation")
		return
	}
	if err := b.db.UpsertConversation(c.ID, c.LastMessageAtMs, data); err != nil {
		b.log.Error().Err(err).Str("conversation_id", c.ID).Msg("failed to persist conversation")
	}
}

func (b *Bridge) persistMessage(m api.Message) {
	if b.db == nil || m.ID == "" || m.ConversationID == "" {
		return
	}
	data, err := json.Marshal(m)
	if err != nil {
		b.log.Error().Err(err).Str("message_id", m.ID).Msg("failed to marshal message")
		return
	}
	if err := b.db.UpsertMessage(m.ID, m.ConversationID, m.TimestampMs, data); err != nil {
		b.log.Error().Err(err).Str("message_id", m.ID).Msg("failed to persist message")
	}
}

func (b *Bridge) cacheMediaFromMessage(m *gmproto.Message) {
	idx := 0
	for _, info := range m.GetMessageInfo() {
		if info == nil {
			continue
		}
		if media := info.GetMediaContent(); media != nil {
			b.recordMediaMeta(m.GetMessageID(), idx, media)
			idx++
		}
		if loc := info.GetLocationContent(); loc != nil {
			if media := loc.GetMediaContent(); media != nil {
				b.recordMediaMeta(m.GetMessageID(), idx, media)
				idx++
			}
		}
	}
}

func (b *Bridge) recordMediaMeta(msgID string, idx int, mc *gmproto.MediaContent) {
	if mc == nil {
		return
	}
	mediaID := mc.GetMediaID()
	rawKey := mc.GetDecryptionKey()
	if mediaID == "" || len(rawKey) == 0 {
		if thumbID := mc.GetThumbnailMediaID(); thumbID != "" && len(mc.GetThumbnailDecryptionKey()) > 0 {
			mediaID = thumbID
			rawKey = mc.GetThumbnailDecryptionKey()
		}
	}
	if mediaID != "" && len(rawKey) > 0 {
		key := make([]byte, len(rawKey))
		copy(key, rawKey)
		b.mu.Lock()
		b.mediaKeys[mediaID] = mediaMeta{
			key:      key,
			mimeType: mc.GetMimeType(),
			fileName: mc.GetMediaName(),
		}
		b.mu.Unlock()
		return
	}
	if data := mc.GetMediaData(); len(data) > 0 && b.db != nil {
		id := mc.GetMediaID()
		if id == "" {
			id = fmt.Sprintf("%s-%d", msgID, idx)
		}
		mimeType := mc.GetMimeType()
		if mimeType == "" {
			mimeType = "application/octet-stream"
		}
		mimeType, data = normalizeMedia(context.Background(), mimeType, data)
		if err := b.db.SaveMedia(id, mimeType, mc.GetMediaName(), data); err != nil {
			b.log.Error().Err(err).Str("media_id", id).Msg("failed to cache inline media")
		}
	}
}
