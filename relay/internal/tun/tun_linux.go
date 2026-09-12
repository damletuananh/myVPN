//go:build linux

package tun

import (
	"fmt"
	"os"
	"os/exec"
	"syscall"
	"unsafe"

	"golang.org/x/sys/unix"
)

const (
	defaultMTU = 1400
)

type ifreq struct {
	name  [unix.IFNAMSIZ]byte
	flags uint16
	_     [22]byte
}

type linuxTun struct {
	file *os.File
	name string
	mtu  int
}

// Open creates and configures a Linux TUN interface.
func Open(name, ipSubnet string) (Device, error) {
	fd, err := unix.Open("/dev/net/tun", os.O_RDWR|unix.O_CLOEXEC, 0)
	if err != nil {
		return nil, fmt.Errorf("failed to open /dev/net/tun: %w", err)
	}

	var req ifreq
	req.flags = unix.IFF_TUN | unix.IFF_NO_PI
	copy(req.name[:], name)

	_, _, errno := syscall.Syscall(
		syscall.SYS_IOCTL,
		uintptr(fd),
		uintptr(unix.TUNSETIFF),
		uintptr(unsafe.Pointer(&req)),
	)
	if errno != 0 {
		_ = unix.Close(fd)
		return nil, fmt.Errorf("TUNSETIFF failed: %w", errno)
	}

	actualName := unix.ByteSliceToString(req.name[:])
	file := os.NewFile(uintptr(fd), actualName)

	tun := &linuxTun{
		file: file,
		name: actualName,
		mtu:  defaultMTU,
	}

	// Configure IP and MTU via iproute2
	if err := tun.configure(ipSubnet); err != nil {
		_ = tun.Close()
		return nil, err
	}

	return tun, nil
}

func (t *linuxTun) configure(ipSubnet string) error {
	// Set MTU and bring interface UP
	cmd := exec.Command("ip", "link", "set", "dev", t.name, "up", "mtu", fmt.Sprintf("%d", t.mtu))
	if out, err := cmd.CombinedOutput(); err != nil {
		return fmt.Errorf("failed to bring up TUN %s: %s (%w)", t.name, string(out), err)
	}

	// Assign IP subnet (e.g. 10.77.0.1/24)
	if ipSubnet != "" {
		cmd = exec.Command("ip", "addr", "add", ipSubnet, "dev", t.name)
		if out, err := cmd.CombinedOutput(); err != nil {
			return fmt.Errorf("failed to assign IP to TUN %s: %s (%w)", t.name, string(out), err)
		}
	}

	return nil
}

func (t *linuxTun) Read(b []byte) (int, error) {
	return t.file.Read(b)
}

func (t *linuxTun) Write(b []byte) (int, error) {
	return t.file.Write(b)
}

func (t *linuxTun) Close() error {
	return t.file.Close()
}

func (t *linuxTun) Name() string {
	return t.name
}

func (t *linuxTun) MTU() int {
	return t.mtu
}
