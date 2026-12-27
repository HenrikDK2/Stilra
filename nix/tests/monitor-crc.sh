# Sourced by the VKMS guest and the offline monitor fixtures.
picture() {
  local frame crc rest row
  row=$(timeout 5 head -n 1 "/sys/kernel/debug/dri/0/crtc-$1/crc/data") || return 1
  read -r frame crc rest <<< "$row"
  [[ $crc =~ ^(0[xX])?([[:xdigit:]]+)$ ]] || return 1
  echo "${BASH_REMATCH[2],,}"
}

one_monitor_changed() {
  if [[ $1 == "$3" ]]; then
    [[ $2 != "$4" ]]
  else
    [[ $2 == "$4" ]]
  fi
}
