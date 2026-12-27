package main

import (
	"context"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"net/http"
	"os"
	"os/signal"
	"strings"
	"syscall"
	"time"

	"github.com/rs/zerolog"
	"go.mau.fi/util/exhttp"

	"github.com/escapefromny/messages/daemon/internal/bridge"
	"github.com/escapefromny/messages/daemon/internal/cookies"
	"github.com/escapefromny/messages/daemon/internal/server"
	"github.com/escapefromny/messages/daemon/internal/store"
	"go.mau.fi/mautrix-gmessages/pkg/libgm"
	"go.mau.fi/mautrix-gmessages/pkg/libgm/events"
)

const defaultListen = "127.0.0.1:8742"

func main() {
	log := zerolog.New(zerolog.ConsoleWriter{Out: os.Stderr, TimeFormat: time.Kitchen}).
		With().Timestamp().Logger()

	cmd := "serve"
	args := os.Args[1:]
	if len(args) > 0 && (args[0] == "serve" || args[0] == "pair" || args[0] == "status" || args[0] == "botguard-js") {
		cmd = args[0]
		args = args[1:]
	}

	var err error
	switch cmd {
	case "pair":
		err = runPair(args, log)
	case "status":
		err = runStatus(args)
	case "botguard-js":
		fmt.Println(libgm.BotGuardExtractJS)
		return
	default:
		err = runServe(args, log)
	}
	if err != nil {
		fmt.Fprintf(os.Stderr, "error: %v\n", err)
		os.Exit(1)
	}
}

func resolveDataDir(flagVal string) (string, error) {
	if flagVal != "" {
		return flagVal, nil
	}
	return store.DefaultDataDir()
}

func runPair(args []string, log zerolog.Logger) error {
	fs := flag.NewFlagSet("pair", flag.ContinueOnError)
	dataDirFlag := fs.String("data-dir", "", "directory for session storage")
	allCookies := fs.Bool("all-cookies", false, "send all parsed cookies instead of filtering to the default set")
	botguardFlag := fs.String("botguard", "", "path to BotGuard token JSON file (or raw JSON from messagesd botguard-js)")
	debug := fs.Bool("debug", false, "enable debug logging for libgm HTTP responses")
	if err := fs.Parse(args); err != nil {
		return err
	}
	if *debug {
		log = log.Level(zerolog.DebugLevel)
	}
	dataDir, err := resolveDataDir(*dataDirFlag)
	if err != nil {
		return err
	}

	fmt.Fprintln(os.Stderr, "Paste Google Messages cookies (JSON object, Cookie header, curl command, or KEY=VALUE lines), then press Ctrl-D:")
	rawBytes, err := io.ReadAll(os.Stdin)
	if err != nil {
		return fmt.Errorf("read cookies from stdin: %w", err)
	}
	parsed, err := cookies.Parse(string(rawBytes))
	if err != nil {
		return err
	}
	if err := cookies.Validate(parsed); err != nil {
		return err
	}

	toSend := cookies.Filter(parsed)
	if *allCookies {
		toSend = parsed
	}
	ad := libgm.NewAuthData()
	ad.SetCookies(toSend)
	if *debug {
		names := make([]string, 0, len(toSend))
		for k := range toSend {
			names = append(names, k)
		}
		log.Debug().Strs("cookies", names).Msg("sending cookies")
	}

	cli := libgm.NewClient(ad, nil, log.With().Str("component", "libgm").Logger(), exhttp.ClientSettings{})
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()
	ctx = log.WithContext(ctx)

	if err := cli.FetchConfig(ctx); err != nil {
		return fmt.Errorf("fetch config: %w", err)
	}

	bgCtx, bgCancel := context.WithCancel(log.WithContext(ctx))
	defer bgCancel()

	var bgToken *libgm.BotGuardToken
	if *botguardFlag != "" {
		bgToken, err = loadBotGuardToken(*botguardFlag)
		if err != nil {
			return err
		}
	}

	emoji, sess, err := cli.StartGaiaPairing(ctx, bgCtx, bgToken)
	if errors.Is(err, events.ErrAttestationRequired) {
		return fmt.Errorf("Google requested a BotGuard attestation token (TachyonError 49). Run `messagesd botguard-js`, paste it into DevTools console on https://messages.google.com/web/config, save the output to bg.json, and re-run with --botguard bg.json: %w", err)
	}
	if err != nil {
		return fmt.Errorf("start gaia pairing: %w", err)
	}
	fmt.Fprintf(os.Stderr, "\nConfirm pairing on your phone by tapping this emoji:\n\n    %s\n\nWaiting for confirmation...\n", emoji)

	phoneID, err := cli.FinishGaiaPairing(ctx, sess)
	if err != nil {
		return fmt.Errorf("finish gaia pairing: %w", err)
	}
	if err := store.SaveSession(dataDir, cli.AuthData); err != nil {
		return err
	}
	cli.Disconnect()

	fmt.Fprintf(os.Stderr, "Paired successfully (phone ID: %s). Session saved to %s/%s\n", phoneID, dataDir, store.SessionFileName)
	return nil
}

func runServe(args []string, log zerolog.Logger) error {
	fs := flag.NewFlagSet("serve", flag.ContinueOnError)
	listen := fs.String("listen", defaultListen, "address to listen on")
	dataDirFlag := fs.String("data-dir", "", "directory for session storage")
	if err := fs.Parse(args); err != nil {
		return err
	}
	dataDir, err := resolveDataDir(*dataDirFlag)
	if err != nil {
		return err
	}

	db, err := store.OpenDB(dataDir)
	if err != nil {
		return err
	}
	defer db.Close()

	b := bridge.New(log, func(ad *libgm.AuthData) error {
		return store.SaveSession(dataDir, ad)
	}, db)

	ad, err := store.LoadSession(dataDir)
	if err != nil {
		return err
	}

	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()

	if ad != nil {
		go func() {
			if err := b.Connect(ctx, ad); err != nil {
				log.Error().Err(err).Msg("failed to connect libgm")
			}
		}()
	} else {
		log.Warn().Str("data_dir", dataDir).Msg("no session found; run 'messagesd pair' to link your phone")
	}

	httpSrv := &http.Server{
		Addr:    *listen,
		Handler: server.New(b),
	}

	go func() {
		<-ctx.Done()
		shutdownCtx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		defer cancel()
		_ = httpSrv.Shutdown(shutdownCtx)
		b.Disconnect()
	}()

	log.Info().Str("listen", *listen).Msg("messagesd listening")
	if err := httpSrv.ListenAndServe(); err != nil && !errors.Is(err, http.ErrServerClosed) {
		return err
	}
	return nil
}

func runStatus(args []string) error {
	fs := flag.NewFlagSet("status", flag.ContinueOnError)
	url := fs.String("url", "http://"+defaultListen, "daemon base URL")
	if err := fs.Parse(args); err != nil {
		return err
	}
	resp, err := http.Get(*url + "/v1/health")
	if err != nil {
		return err
	}
	defer resp.Body.Close()
	_, err = io.Copy(os.Stdout, resp.Body)
	return err
}

func loadBotGuardToken(spec string) (*libgm.BotGuardToken, error) {
	raw := strings.TrimSpace(spec)
	if !strings.HasPrefix(raw, "{") {
		b, err := os.ReadFile(raw)
		if err != nil {
			return nil, fmt.Errorf("read botguard file: %w", err)
		}
		raw = strings.TrimSpace(string(b))
	}
	var wrapper struct {
		BotGuardToken string `json:"botguard_token"`
	}
	if err := json.Unmarshal([]byte(raw), &wrapper); err == nil && wrapper.BotGuardToken != "" {
		raw = wrapper.BotGuardToken
	}
	tok, err := libgm.ParseBotGuardToken(raw)
	if err != nil {
		return nil, err
	}
	tok.Token.IsRetry = 1
	return tok, nil
}
