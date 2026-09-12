//go:build !linux

package tun

import "errors"

// Open returns an error on unsupported platforms.
func Open(name, ipSubnet string) (Device, error) {
	return nil, errors.New("pr4da: TUN interface is only supported natively on Linux (relay daemon)")
}
