package cookies

import (
	"encoding/json"
	"fmt"
	"regexp"
	"slices"
	"strings"
)

// Required contains the cookies Google Messages for Web Gaia pairing requires.
var Required = []string{"SID", "HSID", "OSID", "SSID", "APISID", "SAPISID"}

// Optional contains additional cookies that improve session stability.
var Optional = []string{"__Secure-1PSIDTS", "__Secure-3PSIDTS", "__Secure-OSID", "SIDCC"}

var curlCookieHeaderRe = regexp.MustCompile(`(?i)(?:-H|--header)\s+['"]cookie:\s*([^'"]+)['"]`)
var curlCookieFlagRe = regexp.MustCompile(`(?:-b|--cookie)\s+['"]([^'"]+)['"]`)

// Parse accepts cookies pasted as:
//   - a JSON object ({"SID": "...", ...})
//   - a curl command copied from browser DevTools
//   - a Cookie: header line or semicolon-separated key=value pairs
//   - newline-separated key=value pairs
func Parse(raw string) (map[string]string, error) {
	trimmed := strings.TrimSpace(raw)
	if trimmed == "" {
		return nil, fmt.Errorf("cookie input is empty")
	}

	if strings.HasPrefix(trimmed, "{") {
		var m map[string]string
		if err := json.Unmarshal([]byte(trimmed), &m); err != nil {
			return nil, fmt.Errorf("invalid JSON cookie map: %w", err)
		}
		return normalize(m), nil
	}

	if m := curlCookieHeaderRe.FindStringSubmatch(trimmed); len(m) == 2 {
		return parsePairs(m[1], ";"), nil
	}
	if m := curlCookieFlagRe.FindStringSubmatch(trimmed); len(m) == 2 {
		return parsePairs(m[1], ";"), nil
	}

	if strings.HasPrefix(strings.ToLower(trimmed), "cookie:") {
		trimmed = strings.TrimSpace(trimmed[len("cookie:"):])
	}

	sep := ";"
	if !strings.Contains(trimmed, ";") && strings.Contains(trimmed, "\n") {
		sep = "\n"
	}
	return parsePairs(trimmed, sep), nil
}

func parsePairs(s, sep string) map[string]string {
	out := make(map[string]string)
	for _, part := range strings.Split(s, sep) {
		part = strings.TrimSpace(part)
		if part == "" {
			continue
		}
		k, v, ok := strings.Cut(part, "=")
		if !ok {
			continue
		}
		k = strings.TrimSpace(k)
		v = strings.TrimSpace(v)
		if k != "" && v != "" {
			out[k] = v
		}
	}
	return out
}

func normalize(in map[string]string) map[string]string {
	out := make(map[string]string, len(in))
	for k, v := range in {
		k = strings.TrimSpace(k)
		v = strings.TrimSpace(v)
		if k != "" && v != "" {
			out[k] = v
		}
	}
	return out
}

// Validate checks that every required cookie is present and non-empty.
func Validate(c map[string]string) error {
	var missing []string
	for _, name := range Required {
		if strings.TrimSpace(c[name]) == "" {
			missing = append(missing, name)
		}
	}
	if len(missing) > 0 {
		return fmt.Errorf("missing required cookies: %s", strings.Join(missing, ", "))
	}
	return nil
}

// Filter keeps only required and known optional cookies to avoid forwarding unrelated cookies.
func Filter(c map[string]string) map[string]string {
	out := make(map[string]string)
	for k, v := range c {
		if slices.Contains(Required, k) || slices.Contains(Optional, k) {
			out[k] = v
		}
	}
	return out
}
