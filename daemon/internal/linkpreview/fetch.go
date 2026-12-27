package linkpreview

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"fmt"
	"html"
	"io"
	"net"
	"net/http"
	"net/url"
	"regexp"
	"strings"
	"time"

	"github.com/escapefromny/messages/daemon/internal/api"
)

const (
	maxHTMLBytes  = 512 * 1024
	maxImageBytes = 5 * 1024 * 1024
	fetchTimeout  = 5 * time.Second
	maxRedirects  = 5
	userAgent     = "efny-messages-linkpreview/1.0"
)

var (
	metaTagRe  = regexp.MustCompile(`(?is)<meta\s+[^>]*>`)
	attrRe     = regexp.MustCompile(`(?is)\b([a-zA-Z_:][a-zA-Z0-9_:\-]*)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>` + "`" + `]+))`)
	titleTagRe = regexp.MustCompile(`(?is)<title[^>]*>(.*?)</title>`)
	wsRe       = regexp.MustCompile(`\s+`)
)

// ImageSaver persists a downloaded preview thumbnail so it can be served from /v1/media/{id}.
type ImageSaver func(mediaID, mimeType string, data []byte) error

// Fetch fetches OpenGraph metadata for rawURL. It rejects non-http(s) and private/loopback targets.
func Fetch(ctx context.Context, rawURL string, saveImage ImageSaver) (api.LinkPreview, error) {
	parsed, err := validateURL(ctx, rawURL)
	if err != nil {
		return api.LinkPreview{}, err
	}
	client := &http.Client{
		Timeout: fetchTimeout,
		CheckRedirect: func(req *http.Request, via []*http.Request) error {
			if len(via) >= maxRedirects {
				return errors.New("too many redirects")
			}
			_, err := validateURL(req.Context(), req.URL.String())
			return err
		},
	}

	req, err := http.NewRequestWithContext(ctx, http.MethodGet, parsed.String(), nil)
	if err != nil {
		return api.LinkPreview{}, err
	}
	req.Header.Set("User-Agent", userAgent)
	req.Header.Set("Accept", "text/html,application/xhtml+xml")

	resp, err := client.Do(req)
	if err != nil {
		return api.LinkPreview{}, err
	}
	defer resp.Body.Close()

	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return api.LinkPreview{}, fmt.Errorf("HTTP %d", resp.StatusCode)
	}
	ct := strings.ToLower(resp.Header.Get("Content-Type"))
	if ct != "" && !strings.Contains(ct, "html") {
		return api.LinkPreview{URL: parsed.String(), SiteName: parsed.Hostname()}, nil
	}

	body, err := io.ReadAll(io.LimitReader(resp.Body, maxHTMLBytes))
	if err != nil {
		return api.LinkPreview{}, err
	}
	preview, ogImage := ParseHTML(parsed.String(), string(body))
	if preview.SiteName == "" {
		preview.SiteName = strings.TrimPrefix(parsed.Hostname(), "www.")
	}
	if ogImage != "" && saveImage != nil {
		if imgURL, err := resolveRelative(parsed, ogImage); err == nil {
			if mediaID, mime, data, err := fetchImage(ctx, client, imgURL); err == nil {
				if err := saveImage(mediaID, mime, data); err == nil {
					preview.ImageURL = "/v1/media/" + mediaID
				}
			}
		}
	}
	return preview, nil
}

// ParseHTML extracts OpenGraph metadata and an optional og:image URL from an HTML snippet.
func ParseHTML(pageURL, doc string) (api.LinkPreview, string) {
	preview := api.LinkPreview{URL: pageURL}
	var ogImage, metaDesc string

	for _, tag := range metaTagRe.FindAllString(doc, -1) {
		attrs := parseAttrs(tag)
		key := strings.ToLower(attrs["property"])
		if key == "" {
			key = strings.ToLower(attrs["name"])
		}
		val := cleanText(attrs["content"])
		if val == "" {
			continue
		}
		switch key {
		case "og:title", "twitter:title":
			if preview.Title == "" {
				preview.Title = truncate(val, 160)
			}
		case "og:description", "twitter:description":
			if preview.Description == "" {
				preview.Description = truncate(val, 240)
			}
		case "description":
			if metaDesc == "" {
				metaDesc = truncate(val, 240)
			}
		case "og:site_name":
			if preview.SiteName == "" {
				preview.SiteName = truncate(val, 80)
			}
		case "og:image", "twitter:image":
			if ogImage == "" {
				ogImage = strings.TrimSpace(attrs["content"])
			}
		}
	}
	if preview.Description == "" {
		preview.Description = metaDesc
	}
	if preview.Title == "" {
		if m := titleTagRe.FindStringSubmatch(doc); len(m) == 2 {
			preview.Title = truncate(cleanText(m[1]), 160)
		}
	}
	return preview, ogImage
}

func parseAttrs(tag string) map[string]string {
	out := make(map[string]string)
	for _, m := range attrRe.FindAllStringSubmatch(tag, -1) {
		name := strings.ToLower(m[1])
		val := m[2]
		if val == "" {
			val = m[3]
		}
		if val == "" {
			val = m[4]
		}
		out[name] = html.UnescapeString(val)
	}
	return out
}

func cleanText(s string) string {
	return strings.TrimSpace(wsRe.ReplaceAllString(html.UnescapeString(s), " "))
}

func truncate(s string, max int) string {
	r := []rune(s)
	if len(r) <= max {
		return s
	}
	return strings.TrimSpace(string(r[:max-1])) + "…"
}

func validateURL(ctx context.Context, rawURL string) (*url.URL, error) {
	u, err := url.Parse(strings.TrimSpace(rawURL))
	if err != nil {
		return nil, fmt.Errorf("invalid url: %w", err)
	}
	if u.Scheme != "http" && u.Scheme != "https" {
		return nil, errors.New("only http and https URLs are allowed")
	}
	host := u.Hostname()
	if host == "" {
		return nil, errors.New("missing host")
	}
	if ip := net.ParseIP(host); ip != nil {
		if isBlockedIP(ip) {
			return nil, errors.New("blocked IP address")
		}
		return u, nil
	}
	ips, err := net.DefaultResolver.LookupIPAddr(ctx, host)
	if err != nil {
		return nil, err
	}
	if len(ips) == 0 {
		return nil, errors.New("host resolved to no addresses")
	}
	for _, addr := range ips {
		if isBlockedIP(addr.IP) {
			return nil, errors.New("blocked IP address")
		}
	}
	return u, nil
}

func isBlockedIP(ip net.IP) bool {
	return ip.IsLoopback() || ip.IsPrivate() || ip.IsLinkLocalUnicast() || ip.IsLinkLocalMulticast() || ip.IsUnspecified()
}

func resolveRelative(base *url.URL, ref string) (string, error) {
	u, err := url.Parse(strings.TrimSpace(ref))
	if err != nil {
		return "", err
	}
	resolved := base.ResolveReference(u)
	if resolved.Scheme != "http" && resolved.Scheme != "https" {
		return "", errors.New("unsupported image scheme")
	}
	return resolved.String(), nil
}

// FetchAndCacheImage downloads rawURL (with SSRF/size checks) and saves it via saveImage.
func FetchAndCacheImage(ctx context.Context, rawURL string, saveImage ImageSaver) (string, error) {
	if saveImage == nil {
		return "", errors.New("nil image saver")
	}
	client := &http.Client{
		Timeout: fetchTimeout,
		CheckRedirect: func(req *http.Request, via []*http.Request) error {
			if len(via) >= maxRedirects {
				return errors.New("too many redirects")
			}
			_, err := validateURL(req.Context(), req.URL.String())
			return err
		},
	}
	mediaID, mime, data, err := fetchImage(ctx, client, rawURL)
	if err != nil {
		return "", err
	}
	if err := saveImage(mediaID, mime, data); err != nil {
		return "", err
	}
	return "/v1/media/" + mediaID, nil
}

func fetchImage(ctx context.Context, client *http.Client, rawURL string) (string, string, []byte, error) {
	if _, err := validateURL(ctx, rawURL); err != nil {
		return "", "", nil, err
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, rawURL, nil)
	if err != nil {
		return "", "", nil, err
	}
	req.Header.Set("User-Agent", userAgent)
	req.Header.Set("Accept", "image/*")

	resp, err := client.Do(req)
	if err != nil {
		return "", "", nil, err
	}
	defer resp.Body.Close()

	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return "", "", nil, fmt.Errorf("image HTTP %d", resp.StatusCode)
	}
	data, err := io.ReadAll(io.LimitReader(resp.Body, maxImageBytes))
	if err != nil || len(data) == 0 {
		return "", "", nil, errors.New("empty image")
	}
	mime := http.DetectContentType(data)
	if !strings.HasPrefix(mime, "image/") {
		return "", "", nil, errors.New("not an image")
	}
	sum := sha256.Sum256([]byte(rawURL))
	return "lp-" + hex.EncodeToString(sum[:12]), mime, data, nil
}
