#!/usr/bin/env bash
# Build (or delete) the UTM Linux test VM (Ubuntu 24.04 arm64, Apple Virtualization backend),
# so the example's desktop widgets are checked on real GNOME and KDE desktops in a guest,
# driven over ssh and VNC only (the host's screen is never touched):
#
#   scripts/sh/linux-vm.sh create     # cloud image -> raw 25 GB disk + cloud-init seed + VM, first boot
#   scripts/sh/linux-vm.sh setup      # GNOME + KDE Plasma, GDM autologin, VNC, no lock, build deps, Rust
#   scripts/sh/linux-vm.sh session <gnome-wayland|gnome-xorg|kde>  # autologin session + restart GDM
#   scripts/sh/linux-vm.sh install    # sync the repo, build the example in the guest, install it
#   scripts/sh/linux-vm.sh ssh [cmd]  # shell in the guest (user tauri, key auth)
#   scripts/sh/linux-vm.sh vnc <vncdo args>   # the logged-in session's screen:
#                                     #   vnc capture shot.png | vnc move X Y click 1 | vnc type text
#   scripts/sh/linux-vm.sh start | stop
#   scripts/sh/linux-vm.sh destroy    # stop and delete the VM, its directory and the downloaded image
#                                     # (LINUX_VM_KEEP_IMAGE=1 keeps the image)
#
# VNC of the real session, one server per session type, all on port 5900 with one VNC password:
#   gnome-xorg     x11vnc on the session's X display
#   gnome-wayland, kde   scripts/linux-vm/vnc-bridge.py: the compositor's own screenshot per
#                  frame request (GNOME Shell's Screenshot API / spectacle), input through
#                  uinput devices (Ubuntu's gnome-remote-desktop is RDP-only, krfb on Plasma
#                  Wayland needs a portal dialog accepted at the screen)
# /usr/local/bin/vm-vnc (started from /etc/xdg/autostart) picks the one for the session.
#
# Account: user `tauri`, a test-only password generated at create and kept in $DIR/account
# (outside the repo), ssh key $KEY. Needs: UTM 4.6+ (utmctl, AppleScript), qemu-img, python3.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
DIR="${LINUX_VM_DIR:-$HOME/vm/tauri-widgets-linux}"
VM="${UTM_LINUX_VM:-tauri-widgets-linux}"
KEY="${UTM_LINUX_KEY:-$HOME/.ssh/utm_linux}"
DISK_GB="${LINUX_VM_DISK_GB:-25}"
RAM_MIB="${LINUX_VM_RAM_MIB:-8192}"
CPUS="${LINUX_VM_CPUS:-4}"
# Fixed MAC address: the guest's IP is looked up in the host's DHCP leases by it.
MAC_ADDR="${LINUX_VM_MAC:-8a:5e:00:7a:77:02}"
IMG_URL="${LINUX_VM_IMAGE_URL:-https://cloud-images.ubuntu.com/noble/current/noble-server-cloudimg-arm64.img}"
USER_NAME=tauri
# shellcheck disable=SC1091
[[ ! -f "$DIR/account" ]] || source "$DIR/account"
UTMCTL=/Applications/UTM.app/Contents/MacOS/utmctl
SSH_OPTS=(-i "$KEY" -o BatchMode=yes -o ConnectTimeout=5 -o ServerAliveInterval=10 -o StrictHostKeyChecking=accept-new -o UserKnownHostsFile="$DIR/known_hosts")

log() { echo "linux-vm: $*" >&2; }
vm_exists() { "$UTMCTL" list 2>/dev/null | awk 'NR>1{ $1=""; $2=""; sub(/^  /,""); print }' | grep -qx "$VM"; }
vm_status() { "$UTMCTL" status "$VM" 2>/dev/null || echo missing; }

# The guest's address from /var/db/dhcpd_leases (the lease stores the MAC without leading zeros).
# The seed's network-config sends the MAC as DHCP client id; without it (an older VM)
# systemd-networkd sent a DUID, so the lease named after the VM is the fallback.
guest_ip() {
  local mac
  mac="$(echo "$MAC_ADDR" | awk -F: '{ for (i = 1; i <= NF; i++) { sub(/^0/, "", $i); printf "%s%s", $i, (i < NF ? ":" : "") } }')"
  awk -v m="1,$mac" -v n="$VM" '/^\{/{ ip = ""; name = "" } /ip_address=/{ split($0, a, "="); ip = a[2] } /name=/{ split($0, a, "="); name = a[2] }
    /hw_address=/{ split($0, a, "="); if (a[2] == m && !found) found = ip; if (name == n && !named) named = ip }
    END { if (found) print found; else if (named) print named }' /var/db/dhcpd_leases 2>/dev/null
}
ssh_vm() {
  local ip
  ip="$(guest_ip)"
  [[ -n "$ip" ]] || { log "no DHCP lease for $MAC_ADDR yet"; return 1; }
  ssh "${SSH_OPTS[@]}" "${USER_NAME}@${ip}" "$@"
}
# ssh with the host's network as a SOCKS proxy in the guest (127.0.0.1:$PROXY_PORT): the
# shared-NAT route out of the guest is not always there (a host VPN that takes the default
# route drops the guest's forwarded packets), the host's own connections are. apt
# (/etc/apt/apt.conf.d/90vm-proxy), rustup and cargo (env below) go through it.
PROXY_PORT=18080
PROXY_ENV="RUSTUP_USE_CURL=1 ALL_PROXY=socks5h://127.0.0.1:$PROXY_PORT HTTPS_PROXY=socks5h://127.0.0.1:$PROXY_PORT CARGO_HTTP_PROXY=socks5h://127.0.0.1:$PROXY_PORT"
# A dropped connection (the guest's address changes once, when NetworkManager takes over)
# leaves its sshd holding the port until TCP gives up: that one goes first.
ssh_net() {
  ssh_vm "sudo fuser -k -n tcp $PROXY_PORT >/dev/null 2>&1 || true" </dev/null
  ssh_vm -o ExitOnForwardFailure=yes -R "$PROXY_PORT" "$@"
}
# Wait (bounded) until the guest answers ssh.
wait_ssh() {
  local deadline=$((SECONDS + ${1:-600})) ip=""
  until ip="$(guest_ip)"; [[ -n "$ip" ]] && ssh_vm true 2>/dev/null; do
    (( SECONDS < deadline )) || { log "TIMEOUT waiting for ssh (ip '${ip}')"; return 1; }
    sleep 5
  done
  log "guest up at $ip"
}

create() {
  [[ -x "$UTMCTL" ]] || { log "UTM missing"; exit 1; }
  command -v qemu-img >/dev/null || { log "qemu-img missing (brew install qemu)"; exit 1; }
  if vm_exists; then log "VM '$VM' already exists — run destroy first"; exit 1; fi
  mkdir -p "$DIR"
  [[ -f "$KEY" ]] || ssh-keygen -q -t ed25519 -N "" -C "tauri-widgets-linux-vm" -f "$KEY"

  # Test-only account password and the 8-character VNC password (the
  # VNC auth scheme reads 8 bytes). Kept outside the repo, never printed.
  if [[ ! -f "$DIR/account" ]]; then
    (umask 077; printf 'LINUX_VM_PASSWORD=%q\nLINUX_VM_VNC_PASSWORD=%q\n' \
      "$(LC_ALL=C tr -dc 'A-Za-z0-9' </dev/urandom | head -c 20)" \
      "$(LC_ALL=C tr -dc 'A-Za-z0-9' </dev/urandom | head -c 8)" >"$DIR/account")
  fi
  # shellcheck disable=SC1091
  source "$DIR/account"

  local img="$DIR/cloud.img"
  if [[ ! -s "$img" ]]; then
    log "downloading $(basename "$IMG_URL")"
    curl -fL --retry 5 -C - -o "$img.part" "$IMG_URL"
    curl -fsSL -o "$DIR/SHA256SUMS" "$(dirname "$IMG_URL")/SHA256SUMS"
    local want got
    want="$(awk -v f="*$(basename "$IMG_URL")" '$2 == f { print $1 }' "$DIR/SHA256SUMS")"
    got="$(shasum -a 256 "$img.part" | awk '{ print $1 }')"
    [[ -n "$want" && "$want" == "$got" ]] || { log "checksum mismatch ($got, want '$want')"; rm -f "$img.part"; exit 1; }
    mv "$img.part" "$img"
  fi

  # Virtualization.framework reads raw images only; the file is sparse (APFS), cloud-init's
  # growpart takes the root partition to the full size at first boot.
  log "raw disk ${DISK_GB} GB"
  qemu-img convert -f qcow2 -O raw "$img" "$DIR/disk.img"
  qemu-img resize -f raw "$DIR/disk.img" "${DISK_GB}G" >/dev/null

  log "cloud-init seed"
  local seed="$DIR/seed" hash
  rm -rf "$seed"; mkdir -p "$seed"
  hash="$(openssl passwd -6 -stdin <<<"$LINUX_VM_PASSWORD")"
  printf 'instance-id: %s\nlocal-hostname: %s\n' "$VM-$(date +%s)" "$VM" >"$seed/meta-data"
  # DHCP client id = the MAC, so guest_ip finds the lease by it.
  printf 'version: 2\nethernets:\n  lan:\n    match:\n      macaddress: "%s"\n    dhcp4: true\n    dhcp-identifier: mac\n' "$MAC_ADDR" >"$seed/network-config"
  cat >"$seed/user-data" <<EOF
#cloud-config
users:
  - name: $USER_NAME
    gecos: Tauri Widgets
    groups: [adm, sudo, input, video, render]
    shell: /bin/bash
    sudo: ALL=(ALL) NOPASSWD:ALL
    lock_passwd: false
    passwd: '$hash'
    ssh_authorized_keys:
      - $(cat "$KEY.pub")
ssh_pwauth: false
package_update: false
package_upgrade: false
EOF
  rm -f "$DIR/seed.iso"
  hdiutil makehybrid -quiet -iso -joliet -default-volume-name cidata -o "$DIR/seed.iso" "$seed"
  rm -rf "$seed"

  log "creating UTM VM '$VM' (${RAM_MIB} MiB RAM, ${CPUS} CPUs)"
  osascript <<EOF
tell application "UTM"
  set d to POSIX file "$DIR/disk.img"
  set s to POSIX file "$DIR/seed.iso"
  make new virtual machine with properties {backend:apple, configuration:{name:"$VM", os:linux, memory:$RAM_MIB, cpu cores:$CPUS, drives:{{source:d}, {source:s}}, network interfaces:{{mode:shared, address:"$MAC_ADDR"}}, displays:{{dynamic resolution:false}}}}
end tell
EOF
  # UTM copied (cloned) both files into the VM bundle.
  rm -f "$DIR/disk.img" "$DIR/seed.iso"
  start
  log "created; next: scripts/sh/linux-vm.sh setup"
}

start() {
  [[ "$(vm_status)" == started ]] || "$UTMCTL" start --hide "$VM"
  wait_ssh 900
}

stop() {
  [[ "$(vm_status)" != started ]] || { ssh_vm "sudo poweroff" >/dev/null 2>&1 || true; }
  local deadline=$((SECONDS + 90))
  until [[ "$(vm_status)" != started ]]; do
    (( SECONDS < deadline )) || { log "no clean poweroff in 90 s: force stop"; "$UTMCTL" stop "$VM" || true; break; }
    sleep 3
  done
}

# Runs as root in the guest (`sudo bash -s`); $1 user, $2 VNC password.
guest_setup() {
  cat <<'GUEST'
set -euo pipefail
U="$1"; VNCPW="$2"; PORT="$3"; H="/home/$U"
export DEBIAN_FRONTEND=noninteractive NEEDRESTART_MODE=l
echo "Acquire::http::Proxy \"socks5h://127.0.0.1:$PORT\"; Acquire::https::Proxy \"socks5h://127.0.0.1:$PORT\";" >/etc/apt/apt.conf.d/90vm-proxy
# Nothing else holds the apt lock or reboots the guest during a pass.
systemctl disable --now unattended-upgrades apt-daily.timer apt-daily-upgrade.timer >/dev/null 2>&1 || true
# No "System problem detected" dialog over the session after a crash (it takes the clicks).
systemctl disable --now apport.service >/dev/null 2>&1 || true
sed -i 's/^enabled=1/enabled=0/' /etc/default/apport 2>/dev/null || true
rm -rf /var/crash/*
cloud-init status --wait >/dev/null 2>&1 || true

# No snaps: their store traffic does not take the apt proxy (firefox's preinst waits 30 min
# for the store), and the pass needs none of them.
printf 'Package: snapd firefox thunderbird\nPin: release *\nPin-Priority: -10\n' >/etc/apt/preferences.d/no-snap

# GDM is the one display manager: it starts GNOME (Wayland, Xorg) and Plasma (Wayland).
echo "gdm3 shared/default-x-display-manager select gdm3" | debconf-set-selections
echo "sddm shared/default-x-display-manager select gdm3" | debconf-set-selections
apt-get update -q
# A rerun after an interrupted one.
dpkg --configure -a || true
apt-get purge -y -q firefox thunderbird >/dev/null 2>&1 || true
# Build dependencies: the list of tests/linux/Dockerfile (Xvfb/sway parts left out: real desktops here).
apt-get install -y -q --no-install-recommends \
  build-essential curl pkg-config ca-certificates jq git \
  libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libgtk-layer-shell-dev libxdo-dev \
  x11-utils xdotool imagemagick dbus-x11 at-spi2-core libgl1-mesa-dri mesa-utils \
  fonts-noto-core fonts-noto-cjk fonts-noto-color-emoji patchelf file lld rustup
apt-get install -y -q ubuntu-desktop-minimal x11vnc
apt-get install -y -q --no-install-recommends kde-plasma-desktop plasma-workspace-wayland kde-spectacle \
  xdg-desktop-portal-kde kwin-wayland
apt-get purge -y -q gnome-initial-setup >/dev/null 2>&1 || true
apt-get clean

# Autologin; the session itself is chosen per run (`session`, AccountsService).
cat >/etc/gdm3/custom.conf <<EOF
[daemon]
AutomaticLoginEnable=true
AutomaticLogin=$U
WaylandEnable=true
EOF

# No idle blanking, lock or suspend in GNOME (system dconf defaults) …
mkdir -p /etc/dconf/profile /etc/dconf/db/local.d
printf 'user-db:user\nsystem-db:local\n' >/etc/dconf/profile/user
cat >/etc/dconf/db/local.d/00-vm <<'EOF'
[org/gnome/desktop/session]
idle-delay=uint32 0
[org/gnome/desktop/screensaver]
lock-enabled=false
idle-activation-enabled=false
[org/gnome/desktop/lockdown]
disable-lock-screen=true
[org/gnome/settings-daemon/plugins/power]
sleep-inactive-ac-type='nothing'
sleep-inactive-battery-type='nothing'
idle-dim=false
[org/gnome/desktop/notifications]
show-banners=false
[org/gnome/shell]
welcome-dialog-last-shown-version='999'
EOF
dconf update
# … in Plasma …
install -d -o "$U" -g "$U" "$H/.config"
sudo -u "$U" kwriteconfig5 --file kscreenlockerrc --group Daemon --key Autolock false
sudo -u "$U" kwriteconfig5 --file kscreenlockerrc --group Daemon --key LockOnResume false
sudo -u "$U" kwriteconfig5 --file powermanagementprofilesrc --group AC --group DPMSControl --key idleTime 0
sudo -u "$U" kwriteconfig5 --file powermanagementprofilesrc --group AC --group DimDisplay --key idleTime 0
sudo -u "$U" kwriteconfig5 --file ksmserverrc --group General --key loginMode emptySession
# KWallet off: no first-run wallet dialog over the desktop.
sudo -u "$U" kwriteconfig5 --file kwalletrc --group Wallet --key Enabled false
sudo -u "$U" kwriteconfig5 --file kwalletrc --group Wallet --key "First Use" false
# … and in the guest overall.
systemctl mask sleep.target suspend.target hibernate.target hybrid-sleep.target >/dev/null

# VNC: one password for both servers. The Wayland bridge's uinput devices: /dev/uinput for
# the input group (the user is in it).
install -d -m 700 -o "$U" -g "$U" "$H/.vnc"
x11vnc -storepasswd "$VNCPW" "$H/.vnc/passwd" >/dev/null
chown "$U:$U" "$H/.vnc/passwd"
printf '%s' "$VNCPW" >"$H/.vnc/plain"; chown "$U:$U" "$H/.vnc/plain"; chmod 600 "$H/.vnc/plain"
echo uinput >/etc/modules-load.d/uinput.conf
echo 'KERNEL=="uinput", GROUP="input", MODE="0660"' >/etc/udev/rules.d/60-vm-uinput.rules
install -m 755 /dev/stdin /usr/local/bin/vm-vnc-bridge <<'EOF'
VNC_BRIDGE_PY
EOF

cat >/usr/local/bin/vm-vnc <<'EOF'
#!/bin/sh
# VNC of this session (autostart): x11vnc on X11, vm-vnc-bridge (compositor screenshots +
# uinput) on GNOME and Plasma Wayland.
exec >"$HOME/.vnc/vm-vnc.log" 2>&1
echo "session ${XDG_SESSION_TYPE} ${XDG_CURRENT_DESKTOP} display ${DISPLAY} ${WAYLAND_DISPLAY}"
# One VNC server: an earlier one (a bridge started by vnc-restart outlives its session in
# the user manager) kept 0.0.0.0:5900, so x11vnc got only [::]:5900 and clients the dead one.
for p in $(pgrep -u "$(id -u)" -x 'x11vnc|python3'); do
  case "$(tr '\0' ' ' </proc/$p/cmdline)" in *x11vnc*|*vm-vnc-bridge*) kill "$p" ;; esac
done
sleep 1
case "${XDG_SESSION_TYPE}" in
  x11) exec x11vnc -display "$DISPLAY" -rfbauth "$HOME/.vnc/passwd" -rfbport 5900 -forever -shared -noxdamage -repeat ;;
  wayland) exec /usr/local/bin/vm-vnc-bridge ;;
esac
EOF
chmod 755 /usr/local/bin/vm-vnc
cat >/etc/xdg/autostart/vm-vnc.desktop <<'EOF'
[Desktop Entry]
Type=Application
Name=VM VNC
Exec=/usr/local/bin/vm-vnc
NoDisplay=true
X-GNOME-Autostart-Phase=Application
EOF

# Rust for the example's native build.
# rustup's own client has no SOCKS: its curl backend has.
sudo -iu "$U" env RUSTUP_USE_CURL=1 ALL_PROXY="socks5h://127.0.0.1:$PORT" HTTPS_PROXY="socks5h://127.0.0.1:$PORT" rustup default stable >/dev/null
echo "setup: done"
GUEST
}

setup() {
  vm_exists || { log "no VM '$VM' (create first)"; exit 1; }
  start
  log "installing desktops, VNC, build deps (apt, several minutes)"
  # The bridge's source goes in where the guest script names it.
  guest_setup | awk -v f="$ROOT/scripts/linux-vm/vnc-bridge.py" '$0 == "VNC_BRIDGE_PY" { while ((getline l < f) > 0) print l; next } { print }' | ssh_net "sudo bash -s -- $USER_NAME '$LINUX_VM_VNC_PASSWORD' $PROXY_PORT"
  log "rebooting into GDM"
  ssh_vm "sudo reboot" >/dev/null 2>&1 || true
  sleep 10
  wait_ssh 600
  session gnome-wayland
}

# AccountsService session names (desktop file basenames) and their type.
session_of() {
  case "$1" in
    gnome-wayland) echo "ubuntu wayland" ;;
    gnome-xorg) echo "ubuntu-xorg x11" ;;
    kde) echo "plasmawayland wayland" ;;
    *) log "session: gnome-wayland | gnome-xorg | kde"; return 2 ;;
  esac
}

session() {
  local s t
  read -r s t <<<"$(session_of "${1:?session}")"
  log "autologin session $1 ($s, $t); restarting GDM"
  ssh_vm "set -e
    u=\$(busctl call org.freedesktop.Accounts /org/freedesktop/Accounts org.freedesktop.Accounts FindUserByName s $USER_NAME | awk '{ print \$2 }' | tr -d '\"')
    sudo busctl call org.freedesktop.Accounts \$u org.freedesktop.Accounts.User SetSession s $s
    sudo busctl call org.freedesktop.Accounts \$u org.freedesktop.Accounts.User SetSessionType s $t
    sudo busctl call org.freedesktop.Accounts \$u org.freedesktop.Accounts.User SetXSession s $s
    sudo systemctl restart gdm3"
  # The session is up when its type matches and something listens on 5900.
  local deadline=$((SECONDS + 180))
  until ssh_vm "loginctl show-session \$(loginctl list-sessions --no-legend | awk '\$3 == \"$USER_NAME\" && \$4 == \"seat0\" { print \$1 }' | head -1) -p Type --value 2>/dev/null | grep -qx $t" 2>/dev/null; do
    (( SECONDS < deadline )) || { log "TIMEOUT: no $t session of $USER_NAME on seat0"; return 1; }
    sleep 3
  done
  deadline=$((SECONDS + 120))
  until ssh_vm "ss -ltn | grep -q ':5900 '" 2>/dev/null; do
    (( SECONDS < deadline )) || { log "TIMEOUT: nothing listens on 5900 (guest ~/.vnc/vm-vnc.log)"; return 1; }
    sleep 3
  done
  log "session $1 up, VNC on 5900"
}

install_app() {
  local ex=examples/tauri-plugin-widgets-example
  [[ -f "$ROOT/$ex/dist/index.html" ]] || { log "no $ex/dist (pnpm build && pnpm --dir $ex build)"; exit 1; }
  log "syncing the repo to ~/src (no archive on the guest disk)"
  # Streamed: tar on the host, untar in the guest. COPYFILE_DISABLE: no AppleDouble ._* entries.
  COPYFILE_DISABLE=1 tar --no-xattrs -C "$ROOT" --exclude .git --exclude target --exclude artifacts --exclude node_modules \
    --exclude android/.gradle --exclude android/build --exclude '._*' --exclude .DS_Store --exclude .claude \
    --exclude 'ios-widget/build' --exclude 'macos-widget/build' --exclude docs/.output --exclude docs/.nuxt -czf - . |
    ssh_vm "mkdir -p ~/src && find ~/src -mindepth 1 -maxdepth 1 ! -name target -exec rm -rf {} + && tar -xzf - -C ~/src"
  log "building the example in the guest (debug + custom-protocol: the page from dist, the test hooks on; layer-shell)"
  ssh_net "set -e; cd ~/src/$ex/src-tauri
    $PROXY_ENV CARGO_TARGET_DIR=~/src/target cargo build --features tauri/custom-protocol,tauri-plugin-widgets/layer-shell 2>&1
    sudo install -m 755 ~/src/target/debug/tauri-plugin-widgets-example /usr/local/bin/widget-example
    sudo install -m 644 icons/128x128.png /usr/share/icons/hicolor/128x128/apps/widget-example.png"
  # The launcher with the quick actions as .desktop actions, in the form `tauri-widgets controls`
  # prints for a bundler's desktopTemplate (src-cli/lib/controls.ts desktopActions; ids here are plain).
  local actions
  actions="$(python3 - "$ROOT/$ex/src-tauri/tauri.conf.json" <<'PY'
import json, sys
qa = json.load(open(sys.argv[1]))["plugins"]["widgets"]["controls"].get("quickActions", [])
if qa:
    print("Actions=" + "".join(q["id"] + ";" for q in qa))
    for q in qa:
        print(f"\n[Desktop Action {q['id']}]\nName={q['title']}\nExec=/usr/local/bin/widget-example --tauri-widgets-action={q['id']}")
PY
)"
  {
    printf '[Desktop Entry]\nType=Application\nName=widget-example\nExec=/usr/local/bin/widget-example\nIcon=widget-example\nCategories=Utility;\n'
    printf '%s\n' "$actions"
  } | ssh_vm "sudo tee /usr/share/applications/widget-example.desktop >/dev/null && sudo update-desktop-database -q /usr/share/applications || true"
  log "installed /usr/local/bin/widget-example"
}

vnc() {
  local venv="$ROOT/target/vm-tools/venv" ip
  [[ -x "$venv/bin/vncdo" ]] || { python3 -m venv "$venv" && "$venv/bin/pip" install -q vncdotool; }
  ip="$(guest_ip)"
  [[ -n "$ip" && -n "${LINUX_VM_VNC_PASSWORD:-}" ]] || { log "no guest IP or account (run create)"; exit 1; }
  "$venv/bin/vncdo" -s "${ip}::5900" -p "$LINUX_VM_VNC_PASSWORD" "$@" </dev/null
}

destroy() {
  if vm_exists; then
    log "stopping and deleting VM '$VM'"
    "$UTMCTL" stop "$VM" >/dev/null 2>&1 || true
    local deadline=$((SECONDS + 30))
    until [[ "$(vm_status)" == stopped ]] || (( SECONDS >= deadline )); do sleep 2; done
    osascript -e "tell application \"UTM\" to delete (virtual machine named \"$VM\")"
  else
    log "no VM '$VM'"
  fi
  if [[ -d "$DIR" ]]; then
    if [[ "${LINUX_VM_KEEP_IMAGE:-0}" == 1 && -f "$DIR/cloud.img" ]]; then
      log "removing $DIR except cloud.img (LINUX_VM_KEEP_IMAGE=1)"
      find "$DIR" -mindepth 1 -maxdepth 1 ! -name cloud.img ! -name SHA256SUMS -exec rm -rf {} +
    else
      log "removing $DIR (image, account, known_hosts)"
      rm -rf "${DIR:?}"
    fi
  fi
}

case "${1:-}" in
  create) create ;;
  setup) setup ;;
  session) session "${2:-}" ;;
  install) install_app ;;
  start) start ;;
  stop) stop ;;
  ssh) shift; ssh_vm "$@" ;;
  vnc) shift; vnc "$@" ;;
  ip) guest_ip ;;
  # Reinstall scripts/linux-vm/vnc-bridge.py and restart the session's VNC server.
  vnc-restart)
    ssh_vm "sudo install -m 755 /dev/stdin /usr/local/bin/vm-vnc-bridge" <"$ROOT/scripts/linux-vm/vnc-bridge.py"
    # vm-vnc stops the old server; the user manager has no session type of its own.
    ssh_vm "id=\$(loginctl list-sessions --no-legend | awk '\$3 == \"$USER_NAME\" && \$4 == \"seat0\" { print \$1 }' | head -1)
      systemd-run --user --quiet --collect --setenv=XDG_SESSION_TYPE=\$(loginctl show-session \$id -p Type --value) /usr/local/bin/vm-vnc" ;;
  destroy) destroy ;;
  *) sed -n '2,24p' "$0" >&2; exit 2 ;;
esac
