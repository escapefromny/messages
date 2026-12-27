package linkpreview

import (
	"context"
	"net"
	"testing"
)

func TestParseHTMLOpenGraph(t *testing.T) {
	doc := `
<html><head>
  <title>Fallback Title</title>
  <meta property="og:title" content="Escape &amp; Terminal" />
  <meta property="og:description" content="A fast native terminal." />
  <meta property="og:site_name" content="GitHub" />
  <meta property="og:image" content="https://example.com/card.png" />
</head></html>`

	got, img := ParseHTML("https://github.com/escapefromny/terminal", doc)
	if got.Title != "Escape & Terminal" {
		t.Fatalf("Title = %q, want %q", got.Title, "Escape & Terminal")
	}
	if got.Description != "A fast native terminal." {
		t.Fatalf("Description = %q", got.Description)
	}
	if got.SiteName != "GitHub" {
		t.Fatalf("SiteName = %q", got.SiteName)
	}
	if img != "https://example.com/card.png" {
		t.Fatalf("img = %q", img)
	}
}

func TestParseHTMLFallbacks(t *testing.T) {
	doc := `<html><head><title>  Hello   World </title><meta name="description" content="Plain desc"></head></html>`
	got, img := ParseHTML("https://example.com", doc)
	if got.Title != "Hello World" {
		t.Fatalf("Title = %q, want %q", got.Title, "Hello World")
	}
	if got.Description != "Plain desc" {
		t.Fatalf("Description = %q, want %q", got.Description, "Plain desc")
	}
	if img != "" {
		t.Fatalf("img = %q, want empty", img)
	}
}

func TestValidateURLBlocksPrivateAndLoopback(t *testing.T) {
	for _, raw := range []string{
		"http://127.0.0.1:8742/v1/health",
		"http://10.0.0.1/secret",
		"http://192.168.1.5/",
		"http://[::1]/",
		"file:///etc/passwd",
	} {
		if _, err := validateURL(context.Background(), raw); err == nil {
			t.Errorf("validateURL(%q) succeeded, want error", raw)
		}
	}
	if isBlockedIP(net.ParseIP("1.1.1.1")) {
		t.Fatal("1.1.1.1 should not be blocked")
	}
}
