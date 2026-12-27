package bridge

import (
	"bytes"
	"context"
	"net/http"
	"os/exec"
	"strings"
)

// normalizeMedia sniffs the actual content type of media bytes (since Google Messages
// often labels JPEG thumbnails as image/heic) and transcodes real HEIC/HEIF bytes to JPEG
// using ImageMagick if available.
func normalizeMedia(ctx context.Context, declaredMime string, data []byte) (string, []byte) {
	if len(data) > 0 {
		detected := strings.ToLower(strings.TrimSpace(strings.Split(http.DetectContentType(data), ";")[0]))
		switch detected {
		case "image/jpeg", "image/png", "image/gif", "image/webp", "image/bmp":
			return detected, data
		}
	}
	mt := strings.ToLower(strings.TrimSpace(declaredMime))
	if mt != "image/heic" && mt != "image/heif" {
		if mt == "" {
			return "application/octet-stream", data
		}
		return declaredMime, data
	}
	magick, err := exec.LookPath("magick")
	if err != nil {
		return declaredMime, data
	}
	cmd := exec.CommandContext(ctx, magick, "heic:-", "-auto-orient", "-quality", "88", "jpeg:-")
	cmd.Stdin = bytes.NewReader(data)
	var out bytes.Buffer
	cmd.Stdout = &out
	if err := cmd.Run(); err != nil || out.Len() == 0 {
		return declaredMime, data
	}
	return "image/jpeg", out.Bytes()
}
