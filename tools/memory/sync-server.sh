#!/bin/bash
# A test IMAP server for measuring sync (docs/memory.md, "Sync"): Dovecot's
# official image, its mail on disk in DIR, on loopback ports only, with a
# certificate signed by a CA made for it.
#
#   tools/memory/sync-server.sh start DIR   start it (DIR/env.sh says where)
#   tools/memory/sync-server.sh stop DIR    stop it and remove its container
#
# One user, load@example.org with the password load-pass, which any
# password signs in as (the image's static password database). Fill it with
# tools/memory/fill-mailbox.py. DIR/env.sh exports what
# crates/postrinch-sync/tests/sync_load needs, but for the store.
#
# Not GreenMail, which CI's smoke test uses: GreenMail keeps all its mail in
# its Java heap, 2.7 GB for the 6,000 messages of fill-mailbox.py, which on
# a loaded machine was swapped out and served mail ten times slower.
set -eu
[ $# -eq 2 ] || { sed -n '2,15p' "$0"; exit 2; }
cmd=$1 dir=$2
name=postrinch-load-dovecot
imaps=39993 smtps=39465
case $cmd in
start)
  mkdir -p "$dir/ssl" "$dir/vmail"
  # The container's user must write the mail folder.
  chmod 777 "$dir/vmail"
  cd "$dir/ssl"
  if [ ! -f ca.der ]; then
    openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes \
      -keyout ca.key -out ca.pem -days 30 -subj "/CN=Postrinch load CA" \
      -addext "basicConstraints=critical,CA:TRUE" \
      -addext "keyUsage=critical,keyCertSign,cRLSign" 2>/dev/null
    openssl req -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes \
      -keyout tls.key -out tls.csr -subj "/CN=127.0.0.1" 2>/dev/null
    openssl x509 -req -in tls.csr -CA ca.pem -CAkey ca.key -CAcreateserial \
      -out tls.crt -days 30 -extfile <(printf '%s\n' \
        "subjectAltName=IP:127.0.0.1,DNS:localhost" \
        "extendedKeyUsage=serverAuth" "keyUsage=critical,digitalSignature") 2>/dev/null
    openssl x509 -in ca.pem -outform der -out ca.der
    # Read by the container's own user.
    chmod 644 tls.key
  fi
  docker run -d --name "$name" -e USER_PASSWORD=load-pass \
    -p "127.0.0.1:$imaps:31993" -p "127.0.0.1:$smtps:31465" \
    -v "$dir/ssl/tls.crt:/etc/dovecot/ssl/tls.crt:ro" \
    -v "$dir/ssl/tls.key:/etc/dovecot/ssl/tls.key:ro" \
    -v "$dir/vmail:/srv/vmail" dovecot/dovecot:latest >/dev/null
  cat >"$dir/env.sh" <<EOF
export POSTRINCH_LOAD_IMAPS=127.0.0.1:$imaps POSTRINCH_LOAD_SMTPS=127.0.0.1:$smtps
export POSTRINCH_LOAD_CA=$dir/ssl/ca.der POSTRINCH_LOAD_USER=load@example.org
export POSTRINCH_LOAD_PASSWORD=load-pass
EOF
  echo "IMAPS on 127.0.0.1:$imaps; CA $dir/ssl/ca.pem; . $dir/env.sh"
  ;;
stop)
  docker rm -f "$name" >/dev/null
  ;;
*)
  sed -n '2,15p' "$0"
  exit 2
  ;;
esac
