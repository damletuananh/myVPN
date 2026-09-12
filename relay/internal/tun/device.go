package tun

import "io"

// Device represents a Layer-3 TUN network interface.
type Device interface {
	io.ReadWriteCloser
	Name() string
	MTU() int
}
