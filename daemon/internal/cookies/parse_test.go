package cookies

import (
	"strings"
	"testing"
)

func TestParseJSON(t *testing.T) {
	in := `{"SID":"s1","HSID":"h1","OSID":"o1","SSID":"ss1","APISID":"a1","SAPISID":"sa1","__Secure-1PSIDTS":"t1"}`
	got, err := Parse(in)
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if err := Validate(got); err != nil {
		t.Fatalf("expected valid cookies, got: %v", err)
	}
	if got["__Secure-1PSIDTS"] != "t1" {
		t.Fatalf("expected __Secure-1PSIDTS=t1, got %q", got["__Secure-1PSIDTS"])
	}
}

func TestParseCookieHeader(t *testing.T) {
	in := "Cookie: SID=s1; HSID=h1; OSID=o1; SSID=ss1; APISID=a1; SAPISID=sa1; OTHER=skip"
	got, err := Parse(in)
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if err := Validate(got); err != nil {
		t.Fatalf("expected valid cookies, got: %v", err)
	}
	filtered := Filter(got)
	if _, ok := filtered["OTHER"]; ok {
		t.Fatalf("expected OTHER to be filtered out")
	}
}

func TestParseCurlHeaderAndFlag(t *testing.T) {
	curlH := `curl 'https://messages.google.com/web/config' -H 'cookie: SID=s1; HSID=h1; OSID=o1; SSID=ss1; APISID=a1; SAPISID=sa1'`
	got, err := Parse(curlH)
	if err != nil {
		t.Fatalf("unexpected error for -H: %v", err)
	}
	if err := Validate(got); err != nil {
		t.Fatalf("expected valid cookies for -H, got: %v", err)
	}

	curlB := `curl 'https://messages.google.com/web/config' -b 'SID=s1; HSID=h1; OSID=o1; SSID=ss1; APISID=a1; SAPISID=sa1'`
	got, err = Parse(curlB)
	if err != nil {
		t.Fatalf("unexpected error for -b: %v", err)
	}
	if err := Validate(got); err != nil {
		t.Fatalf("expected valid cookies for -b, got: %v", err)
	}
}

func TestParseNewlineSeparated(t *testing.T) {
	in := "SID=s1\nHSID=h1\nOSID=o1\nSSID=ss1\nAPISID=a1\nSAPISID=sa1\n"
	got, err := Parse(in)
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if err := Validate(got); err != nil {
		t.Fatalf("expected valid cookies, got: %v", err)
	}
}

func TestValidateMissing(t *testing.T) {
	err := Validate(map[string]string{"SID": "s1"})
	if err == nil {
		t.Fatalf("expected error for missing cookies")
	}
	if !strings.Contains(err.Error(), "SAPISID") {
		t.Fatalf("expected SAPISID in error, got: %v", err)
	}
}
