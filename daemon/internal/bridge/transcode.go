package bridge

import (
	"bytes"
	"context"
	"fmt"
	"os/exec"
	"strings"
)

// maybeTranscodeHEIC converts HEIC/HEIF images to JPEG using ImageMagick if available.
// If the input is not HEIC/HEIF or magick is unavailable, it returns the original bytes unchanged.
func maybeTranscodeHEIC(ctx context.Context, mimeType string, data []byte) (string, []byte) {
	mt := strings.ToLower(strings.TrimSpace(mimeType))
	if mt != "image/heic" && mt != "image/heif" {
		return mimeType, data
	}
	magick, err := exec.LookPath("magick")
	if err != nil {
		return mimeType, data
	}
	cmd := exec.CommandContext(ctx, magick, "heic:-", "-auto-orient", "-quality", "88", "jpeg:-")
	cmd.Stdin = bytes.NewReader(data)
	var out, stderr bytes.Buffer
	cmd.Stdout = &out
	cmd.Stderr = &stderr
	if err := cmd.Run(); err != nil || out.Len() == 0 {
		_ = fmt.Sprintf("heic transcode failed: %v %s", err, stderr.String())
		return mimeType, data
	}
	return "image/jpeg", out.Bytes()
}
