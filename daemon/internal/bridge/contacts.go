package bridge

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"image"
	"image/jpeg"
	"image/png"
	"net/http"
	"os"
	"strings"

	"github.com/escapefromny/messages/daemon/internal/api"
	"github.com/escapefromny/messages/daemon/internal/store"
	"go.mau.fi/mautrix-gmessages/pkg/libgm/gmproto"
)

const maxContactPages = 10

func (b *Bridge) ListContacts(ctx context.Context, query string, refresh bool) ([]api.Contact, error) {
	var contacts []api.Contact
	if !refresh && b.db != nil {
		if rows, err := b.db.ListContacts(); err == nil && len(rows) > 0 {
			contacts = make([]api.Contact, 0, len(rows))
			for _, raw := range rows {
				var c api.Contact
				if json.Unmarshal(raw, &c) == nil {
					contacts = append(contacts, c)
				}
			}
		}
	}
	if len(contacts) == 0 {
		fetched, err := b.syncContacts(ctx)
		if err != nil {
			return nil, err
		}
		contacts = fetched
	}
	return filterContacts(contacts, query), nil
}

func (b *Bridge) syncContacts(ctx context.Context) ([]api.Contact, error) {
	cli, err := b.requireClient()
	if err != nil {
		return nil, err
	}
	var (
		all       []api.Contact
		seen      = make(map[string]struct{})
		pageToken string
	)
	for range maxContactPages {
		resp, err := cli.ListContacts(ctx, pageToken)
		if err != nil {
			return nil, err
		}
		for _, raw := range resp.GetContacts() {
			if raw == nil {
				continue
			}
			c := api.MapContact(raw)
			if c.ID == "" {
				continue
			}
			if _, dup := seen[c.ID]; dup {
				continue
			}
			seen[c.ID] = struct{}{}
			all = append(all, c)
		}
		next := resp.GetNextPageToken()
		if next == "" || next == pageToken {
			break
		}
		pageToken = next
	}
	if b.db != nil {
		rows := make([]store.ContactRow, 0, len(all))
		for _, c := range all {
			data, err := json.Marshal(c)
			if err != nil {
				continue
			}
			rows = append(rows, store.ContactRow{
				ID:    c.ID,
				Name:  c.Name,
				Phone: c.Phone,
				Data:  data,
			})
		}
		if err := b.db.ReplaceContacts(rows); err != nil {
			b.log.Error().Err(err).Msg("failed to persist contacts")
		}
	}
	return all, nil
}

func (b *Bridge) GetContactAvatar(ctx context.Context, contactID string) (string, []byte, error) {
	contactID = strings.TrimSpace(contactID)
	if contactID == "" {
		return "", nil, os.ErrNotExist
	}
	cacheKey := "avatar-v2-" + contactID
	if b.db != nil {
		entry, data, err := b.db.GetMedia(cacheKey)
		if err == nil {
			return entry.MimeType, data, nil
		}
		if !errors.Is(err, os.ErrNotExist) {
			return "", nil, err
		}
	}
	cli, err := b.requireClient()
	if err != nil {
		return "", nil, err
	}
	resp, err := cli.GetContactThumbnail(ctx, contactID)
	if err != nil {
		return "", nil, err
	}
	var imgBytes []byte
	for _, t := range resp.GetThumbnail() {
		if t != nil && len(t.GetData().GetImageBuffer()) > 0 {
			imgBytes = t.GetData().GetImageBuffer()
			break
		}
	}
	if len(imgBytes) == 0 {
		return "", nil, os.ErrNotExist
	}
	mime := http.DetectContentType(imgBytes)
	if !strings.HasPrefix(mime, "image/") {
		return "", nil, os.ErrNotExist
	}
	mime, imgBytes = trimAvatarFringe(mime, imgBytes)
	if b.db != nil {
		if err := b.db.SaveMedia(cacheKey, mime, "", imgBytes); err != nil {
			b.log.Error().Err(err).Str("contact_id", contactID).Msg("failed to cache contact avatar")
		}
	}
	return mime, imgBytes, nil
}

// trimAvatarFringe shaves ~4% off each edge to remove baked-in white corner halos on Google avatars.
func trimAvatarFringe(mime string, raw []byte) (string, []byte) {
	img, format, err := image.Decode(bytes.NewReader(raw))
	if err != nil {
		return mime, raw
	}
	b := img.Bounds()
	w, h := b.Dx(), b.Dy()
	insetX, insetY := w/25, h/25
	if insetX < 1 || insetY < 1 || w-insetX*2 < 16 || h-insetY*2 < 16 {
		return mime, raw
	}
	type subImager interface {
		SubImage(r image.Rectangle) image.Image
	}
	si, ok := img.(subImager)
	if !ok {
		return mime, raw
	}
	cropped := si.SubImage(image.Rect(b.Min.X+insetX, b.Min.Y+insetY, b.Max.X-insetX, b.Max.Y-insetY))
	var out bytes.Buffer
	switch format {
	case "png":
		if err := png.Encode(&out, cropped); err != nil {
			return mime, raw
		}
		return "image/png", out.Bytes()
	case "jpeg":
		if err := jpeg.Encode(&out, cropped, &jpeg.Options{Quality: 92}); err != nil {
			return mime, raw
		}
		return "image/jpeg", out.Bytes()
	default:
		return mime, raw
	}
}

func (b *Bridge) GetOrCreateConversation(ctx context.Context, phoneNumbers []string, groupName string) (api.Conversation, error) {
	cli, err := b.requireClient()
	if err != nil {
		return api.Conversation{}, err
	}
	numbers := make([]*gmproto.ContactNumber, 0, len(phoneNumbers))
	for _, raw := range phoneNumbers {
		num := strings.TrimSpace(raw)
		if num == "" {
			continue
		}
		numbers = append(numbers, &gmproto.ContactNumber{
			MysteriousInt: 2,
			Number:        num,
			Number2:       num,
		})
	}
	if len(numbers) == 0 {
		return api.Conversation{}, errors.New("at least one phone number is required")
	}
	req := &gmproto.GetOrCreateConversationRequest{
		Numbers: numbers,
	}
	groupName = strings.TrimSpace(groupName)
	if len(numbers) > 1 && groupName != "" {
		req.RCSGroupName = &groupName
	}
	resp, err := cli.GetOrCreateConversation(ctx, req)
	if err == nil && resp.GetStatus() == gmproto.GetOrCreateConversationResponse_CREATE_RCS {
		if req.RCSGroupName == nil {
			empty := ""
			req.RCSGroupName = &empty
		}
		create := true
		req.CreateRCSGroup = &create
		resp, err = cli.GetOrCreateConversation(ctx, req)
	}
	if err != nil {
		return api.Conversation{}, fmt.Errorf("get or create conversation: %w", err)
	}
	if resp.GetConversation() == nil {
		return api.Conversation{}, errors.New("phone returned empty conversation")
	}
	mapped := api.MapConversation(resp.GetConversation())
	if len(numbers) > 1 && mapped.ID != "" {
		if _, err := cli.GetConversationType(ctx, mapped.ID); err != nil {
			b.log.Warn().Err(err).Str("conv_id", mapped.ID).Msg("GetConversationType after group create failed")
		}
	}
	b.persistConversation(mapped)
	return mapped, nil
}

func filterContacts(contacts []api.Contact, query string) []api.Contact {
	q := strings.ToLower(strings.TrimSpace(query))
	if q == "" {
		return contacts
	}
	qDigits := onlyDigits(q)
	out := make([]api.Contact, 0)
	for _, c := range contacts {
		if strings.Contains(strings.ToLower(c.Name), q) ||
			strings.Contains(strings.ToLower(c.FormattedPhone), q) ||
			strings.Contains(strings.ToLower(c.Phone), q) ||
			(qDigits != "" && strings.Contains(onlyDigits(c.Phone), qDigits)) {
			out = append(out, c)
		}
	}
	return out
}

func onlyDigits(s string) string {
	var b strings.Builder
	for _, r := range s {
		if r >= '0' && r <= '9' {
			b.WriteRune(r)
		}
	}
	return b.String()
}
