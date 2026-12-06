#!/usr/bin/env bash
# Build (or delete) the UTM macOS test VM, so native widgets, Notification Centre and
# Controls are checked in a guest instead of on the owner's desktop:
#
#   scripts/sh/mac-vm.sh create     # IPSW (host major version) + VM + macOS install
#   scripts/sh/mac-vm.sh wait-install  # resume waiting for an install already started
#   scripts/sh/mac-vm.sh setup      # first boot: account, SSH key, no sleep (see below)
#   scripts/sh/mac-vm.sh install [app]  # copy the built example into the guest and register it
#   scripts/sh/mac-vm.sh ssh [cmd]  # shell in the guest
#   scripts/sh/mac-vm.sh destroy    # stop and delete the VM and the IPSW
#
#   scripts/sh/mac-vm.sh vnc <vncdo args>  # screen of the guest without touching the host's:
#                                    #   vnc capture shot.png | vnc move X Y click 1 | vnc type text
#
# Account: whatever you create in Setup Assistant; `setup` takes MAC_VM_USER and MAC_VM_PASSWORD
# once and keeps them in $DIR/account (test VM only, outside the repo). Host macOS 27+: UTM
# provisions that account itself, no clicks. Older hosts: create it in the UTM window and turn on
# Remote Login and Remote Management (General > Sharing); `setup` waits for SSH and does the rest:
# SSH key, auto login (so the console is never at the login window), no sleep or lock, VNC.
#
# Needs: UTM 5 (utmctl, AppleScript), python3, ~45 GiB free while the IPSW (~18 GiB) exists.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
DIR="${MAC_VM_DIR:-$HOME/vm/tauri-widgets-mac}"
VM="${UTM_MAC_VM:-macOS}"
KEY="${UTM_MAC_KEY:-$HOME/.ssh/utm_mac}"
DISK_MIB="${MAC_VM_DISK_MIB:-65536}"
RAM_MIB="${MAC_VM_RAM_MIB:-8192}"
CPUS="${MAC_VM_CPUS:-4}"
# Fixed MAC address: the guest's IP is looked up in the host's DHCP leases by it.
MAC_ADDR="${MAC_VM_MAC:-8a:5e:00:7a:77:01}"
# shellcheck disable=SC1091
[[ ! -f "$DIR/account" ]] || source "$DIR/account"
USER_NAME="${MAC_VM_USER:-tauri}"
UTMCTL=/Applications/UTM.app/Contents/MacOS/utmctl

log() { echo "mac-vm: $*"; }
vm_exists() { "$UTMCTL" list 2>/dev/null | awk 'NR>1{ $1=""; $2=""; sub(/^  /,""); print }' | grep -qx "$VM"; }

# The guest's address from /var/db/dhcpd_leases (the lease stores the MAC without leading zeros).
guest_ip() {
  local mac
  mac="$(echo "$MAC_ADDR" | awk -F: '{ for (i = 1; i <= NF; i++) { sub(/^0/, "", $i); printf "%s%s", $i, (i < NF ? ":" : "") } }')"
  awk -v m="1,$mac" '/ip_address=/{ split($0, a, "="); ip = a[2] } /hw_address=/{ split($0, a, "="); if (a[2] == m) found = ip } END { if (found) print found }' /var/db/dhcpd_leases 2>/dev/null
}
ssh_vm() {
  local ip
  ip="$(guest_ip)"
  [[ -n "$ip" ]] || { log "no DHCP lease for $MAC_ADDR yet"; return 1; }
  ssh -i "$KEY" -o BatchMode=yes -o ConnectTimeout=5 -o StrictHostKeyChecking=accept-new -o UserKnownHostsFile="$DIR/known_hosts" "${USER_NAME}@${ip}" "$@"
}
host_major() { sw_vers -productVersion | cut -d. -f1; }

create() {
  [[ -x "$UTMCTL" ]] || { log "UTM missing"; exit 1; }
  if vm_exists; then log "VM '$VM' already exists — run destroy first"; exit 1; fi
  mkdir -p "$DIR"
  [[ -f "$KEY" ]] || ssh-keygen -q -t ed25519 -N "" -C "tauri-widgets-mac-vm" -f "$KEY"

  # The newest VirtualMac restore image with the host's major version: a newer guest major
  # than the host fails to install (Apple's own catalog lists only the newest, 27.x on a 26
  # host, and VZMacOSRestoreImage.fetchLatestSupported fails from a CLI process). The list
  # comes from the ipsw.me index; the file itself only from Apple's CDN. MAC_VM_IPSW_URL overrides.
  # Downloaded here so `destroy` removes it with the VM.
  local ipsw="$DIR/restore.ipsw"
  if [[ ! -s "$ipsw" ]]; then
    local url="${MAC_VM_IPSW_URL:-}"
    if [[ -z "$url" ]]; then
      log "looking up the newest macOS $(host_major).x VirtualMac restore image"
      url="$(curl -fsSL 'https://api.ipsw.me/v4/device/VirtualMac2,1?type=ipsw' | python3 -c 'import json,sys
major=sys.argv[1]
fw=[f for f in json.load(sys.stdin)["firmwares"] if f["version"].split(".")[0]==major]
print(fw[0]["url"] if fw else "")' "$(host_major)")"
    fi
    [[ "$url" == https://updates.cdn-apple.com/* ]] || { log "no Apple restore image URL (got '$url')"; exit 1; }
    log "downloading $(basename "$url") -> $ipsw"
    curl -fL --retry 5 -C - -o "$ipsw.part" "$url"
    mv "$ipsw.part" "$ipsw"
  fi

  log "creating UTM VM '$VM' (${RAM_MIB} MiB RAM, ${CPUS} CPUs, ${DISK_MIB} MiB disk)"
  osascript <<EOF
tell application "UTM"
  set img to POSIX file "$ipsw"
  make new virtual machine with properties {backend:apple, configuration:{name:"$VM", os:macOS, memory:$RAM_MIB, cpu cores:$CPUS, macRecoveryIpsw:img, drives:{{guest size:$DISK_MIB}}, network interfaces:{{mode:shared, address:"$MAC_ADDR"}}}}
end tell
EOF

  log "installing macOS from the IPSW"
  osascript -e "tell application \"UTM\" to install (virtual machine named \"$VM\")"
  wait_install
  log "installed; next: scripts/sh/mac-vm.sh setup"
}

wait_install() {
  local p
  while :; do
    # The reply prints as "installing:true, progress:0.42"; its fields are not addressable from AppleScript.
    p="$(osascript -e "tell application \"UTM\" to return query install (virtual machine named \"$VM\")")"
    [[ "$p" == *installing:true* ]] || break
    log "install $(sed -E 's/.*progress:([0-9.]+).*/\1/' <<<"$p")"
    sleep 30
  done
  if [[ "${MAC_VM_KEEP_IPSW:-0}" != 1 ]]; then rm -f "$DIR/restore.ipsw"; log "IPSW removed (MAC_VM_KEEP_IPSW=1 keeps it)"; fi
}

setup() {
  vm_exists || { log "no VM '$VM' (create first)"; exit 1; }
  local pw="${MAC_VM_PASSWORD:?set MAC_VM_PASSWORD (and MAC_VM_USER) to the guest account}"
  if (( $(host_major) >= 27 )); then
    log "starting with guest provisioning (user $USER_NAME, auto login, Remote Login)"
    osascript -e "tell application \"UTM\" to start (virtual machine named \"$VM\") provisioning {username:\"$USER_NAME\", password:\"$pw\", automatic login:true, remote login:true}"
  else
    "$UTMCTL" start "$VM" || true
    log "host macOS $(sw_vers -productVersion) < 27: UTM cannot provision. In the UTM window finish Setup"
    log "Assistant: account '$USER_NAME' with MAC_VM_PASSWORD, skip Apple ID, then"
    log "System Settings > General > Sharing > Remote Login on. Waiting for SSH (up to 60 min)."
  fi

  local deadline=$((SECONDS + 3600)) ip=""
  until [[ -n "$ip" ]] && nc -z -G 3 "$ip" 22 2>/dev/null; do
    (( SECONDS < deadline )) || { log "timeout waiting for SSH"; exit 1; }
    sleep 10
    ip="$(guest_ip)"
  done
  log "guest at $ip; installing the SSH key"
  # The one password login: sshpass is not on macOS, so ssh reads the password from SSH_ASKPASS.
  local askpass="$DIR/askpass"
  printf '#!/bin/sh\nprintf %%s "$MAC_VM_PASSWORD"\n' >"$askpass"
  chmod 700 "$askpass"
  SSH_ASKPASS="$askpass" SSH_ASKPASS_REQUIRE=force ssh -o StrictHostKeyChecking=accept-new -o UserKnownHostsFile="$DIR/known_hosts" \
    -o PreferredAuthentications=password,keyboard-interactive "${USER_NAME}@${ip}" \
    "mkdir -p ~/.ssh && chmod 700 ~/.ssh && cat >> ~/.ssh/authorized_keys && chmod 600 ~/.ssh/authorized_keys" <"$KEY.pub"
  rm -f "$askpass"

  # Setup Assistant's "full name" also logs in over SSH, but loginwindow and ARD want the short name.
  USER_NAME="$(ssh_vm id -un)"
  (umask 077; printf 'MAC_VM_USER=%q\nMAC_VM_PASSWORD=%q\n' "$USER_NAME" "$pw" >"$DIR/account")

  log "no sleep, no screen saver, no lock (sudo with the account password)"
  ssh_vm "echo '$pw' | sudo -S pmset -a sleep 0 displaysleep 0 disksleep 0 >/dev/null; defaults -currentHost write com.apple.screensaver idleTime 0; echo '$pw' | sudo -S sysadminctl -screenLock off -password '$pw' 2>/dev/null || true"

  # Auto login: /etc/kcpassword is the password XOR-ed with Apple's fixed key, NUL-padded to a multiple of 12.
  # Encoded here (the guest has no python3 until the Command Line Tools are installed).
  log "auto login as $USER_NAME"
  python3 -c 'import sys
k=[0x7D,0x89,0x52,0x23,0xD2,0xBC,0xDD,0xEA,0xA3,0xB9,0x1F]
p=sys.argv[1].encode(); p+=b"\0"*(-len(p)%12)
sys.stdout.buffer.write(bytes(b^k[i%11] for i,b in enumerate(p)))' "$pw" | ssh_vm "cat > ~/.kcpassword"
  ssh_vm "echo '$pw' | sudo -S sh -c 'mv ~$USER_NAME/.kcpassword /etc/kcpassword && chown root:wheel /etc/kcpassword && chmod 600 /etc/kcpassword && defaults write /Library/Preferences/com.apple.loginwindow autoLoginUser $USER_NAME' 2>/dev/null"

  # `vnc` logs in with Apple's ARD auth as this user, which shows its console (plain VNC auth
  # gets a separate login screen).
  log "VNC access (Remote Management must be on)"
  local k=/System/Library/CoreServices/RemoteManagement/ARDAgent.app/Contents/Resources/kickstart
  ssh_vm "echo '$pw' | sudo -S $k -configure -allowAccessFor -specifiedUsers >/dev/null 2>&1; echo '$pw' | sudo -S $k -configure -users $USER_NAME -access -on -privs -all >/dev/null 2>&1; echo '$pw' | sudo -S $k -restart -agent >/dev/null 2>&1"

  log "rebooting into the auto-login session"
  ssh_vm "echo '$pw' | sudo -S shutdown -r now >/dev/null 2>&1" || true
  log "ready: scripts/sh/mac-vm.sh install"
}

install_app() {
  local src="${1:-${ROOT}/examples/tauri-plugin-widgets-example/src-tauri/target/release/bundle/macos/widget-example.app}"
  [[ -d "$src" ]] || { log "no app at $src (pnpm build:example macos)"; exit 1; }
  local name
  name="$(basename "$src")"
  log "copying $name into the guest"
  ssh_vm "rm -rf ~/stage && mkdir -p ~/stage/scripts/sh"
  # ditto keeps signatures and extended attributes; no quarantine bit is set over ssh.
  ditto -c -k --keepParent "$src" - | ssh_vm "cd ~/stage && ditto -x -k - ."
  ssh_vm "cat > ~/stage/scripts/sh/macos-install-example.sh" <"$ROOT/scripts/sh/macos-install-example.sh"
  ssh_vm "bash ~/stage/scripts/sh/macos-install-example.sh ~/stage/$name"
}

vnc() {
  local venv="$ROOT/target/vm-tools/venv" ip
  [[ -x "$venv/bin/vncdo" ]] || { python3 -m venv "$venv" && "$venv/bin/pip" install -q vncdotool; }
  ip="$(guest_ip)"
  [[ -n "$ip" && -n "${MAC_VM_PASSWORD:-}" ]] || { log "no guest IP or account (run setup)"; exit 1; }
  "$venv/bin/vncdo" -s "$ip" -u "$USER_NAME" -p "$MAC_VM_PASSWORD" "$@" </dev/null
}

destroy() {
  if vm_exists; then
    log "stopping and deleting VM '$VM'"
    "$UTMCTL" stop "$VM" >/dev/null 2>&1 || true
    sleep 3
    osascript -e "tell application \"UTM\" to delete (virtual machine named \"$VM\")"
  else
    log "no VM '$VM'"
  fi
  if [[ -d "$DIR" ]]; then
    log "removing $DIR (IPSW, account, known_hosts)"
    rm -rf "${DIR:?}"
  fi
}

case "${1:-}" in
  create) create ;;
  wait-install) wait_install ;;
  setup) setup ;;
  install) install_app "${2:-}" ;;
  ssh) shift; ssh_vm "$@" ;;
  vnc) shift; vnc "$@" ;;
  destroy) destroy ;;
  *) echo "usage: $0 create|wait-install|setup|install [app]|ssh [cmd]|vnc <vncdo args>|destroy" >&2; exit 2 ;;
esac
