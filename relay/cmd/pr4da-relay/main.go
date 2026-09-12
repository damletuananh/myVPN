package main

import (
	"flag"
	"fmt"
	"log"
	"os"
	"os/signal"
	"syscall"

	"github.com/pr4d3/pr4daVPN/relay/internal/api"
	"github.com/pr4d3/pr4daVPN/relay/internal/auth"
	"github.com/pr4d3/pr4daVPN/relay/internal/server"
	"github.com/pr4d3/pr4daVPN/relay/internal/tun"
)

const version = "1.0.0"

func main() {
	listenAddr := flag.String("listen", ":51820", "UDP listen address for client tunnel connections")
	apiAddr := flag.String("api-addr", ":51821", "HTTP listen address for Admin REST API")
	tunName := flag.String("tun", "pr4da0", "Linux virtual TUN interface name")
	tunSubnet := flag.String("subnet", "10.77.0.1/24", "Virtual IPv4 subnet assigned to the TUN interface")
	keysPath := flag.String("keys", "/etc/pr4da/keys.json", "Path to the JSON database storing access keys")
	adminKey := flag.String("admin-key", "", "Default Admin Master Key to seed if database is empty")
	showVersion := flag.Bool("version", false, "Print relay version and exit")

	flag.Parse()

	if *showVersion {
		fmt.Printf("pr4da-relay v%s (Linux amd64)\n", version)
		os.Exit(0)
	}

	log.Printf("==========================================================")
	log.Printf("  pr4daVPN Relay Server Daemon v%s", version)
	log.Printf("==========================================================")

	// 1. Initialize Key Manager
	km, err := auth.NewKeyManager(*keysPath, *adminKey)
	if err != nil {
		log.Fatalf("[-] Failed to initialize key manager: %v", err)
	}
	log.Printf("[+] Key Manager initialized with %d registered key(s)", len(km.List()))

	// Print Master Key if it was newly seeded
	for _, k := range km.List() {
		if k.Role == auth.RoleAdmin {
			log.Printf("[+] Active Admin Master Key: %s", k.Key)
			break
		}
	}

	// 2. Open Linux TUN Interface
	tunDev, err := tun.Open(*tunName, *tunSubnet)
	if err != nil {
		log.Fatalf("[-] Failed to open TUN interface %s: %v", *tunName, err)
	}
	log.Printf("[+] Linux TUN interface [%s] opened and brought UP (Subnet: %s, MTU: %d)",
		tunDev.Name(), *tunSubnet, tunDev.MTU())

	// 3. Initialize and Start UDP Tunnel Server
	srv := server.NewServer(*listenAddr, tunDev, km)
	if err := srv.Start(); err != nil {
		log.Fatalf("[-] Failed to start tunnel server: %v", err)
	}

	// 4. Initialize and Start Admin REST API Server
	var apiSrv *api.Server
	if *apiAddr != "" {
		apiSrv = api.NewServer(*apiAddr, km, srv.Sessions(), 51820, tunDev.Name())
		if err := apiSrv.Start(); err != nil {
			log.Printf("[-] Failed to start Admin REST API: %v", err)
		}
	}

	// 5. Wait for termination signals (SIGINT, SIGTERM)
	sigChan := make(chan os.Signal, 1)
	signal.Notify(sigChan, os.Interrupt, syscall.SIGTERM)

	sig := <-sigChan
	log.Printf("[!] Received signal %v - initiating graceful shutdown...", sig)

	if apiSrv != nil {
		_ = apiSrv.Stop()
	}
	srv.Stop()
	log.Printf("[+] pr4da-relay daemon shutdown complete")
}
