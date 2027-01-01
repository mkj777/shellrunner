#!/usr/bin/env bash
# Loads CERTIFICATE (base64 .p12) with PASSWORD into a keychain of this CI run and checks it, so that
# Xcode finds a key and never creates a certificate of its own. Needs KEY, KEY_ID and ISSUER too.
set -euo pipefail

die() { echo "::error::$1 See \"Signing\" under \"The iPhone app\" in docs/architecture.md."; exit 1; }

[ -n "${CERTIFICATE:-}" ] || die "The secret IOS_CERTIFICATE is missing in the environment release."
[ -n "${PASSWORD:-}" ] || die "The secret IOS_CERTIFICATE_PASSWORD is missing in the environment release."
[ -n "${KEY:-}" ] && [ -n "${KEY_ID:-}" ] && [ -n "${ISSUER:-}" ] || die "The App Store Connect API key is missing."

keychain="$RUNNER_TEMP/ios-signing.keychain-db"
p12="$RUNNER_TEMP/ios.p12"
pem="$RUNNER_TEMP/ios.pem"
trap 'rm -f "$p12"' EXIT
printf '%s' "$CERTIFICATE" | base64 --decode > "$p12" || die "IOS_CERTIFICATE is not base64."

own=$(openssl rand -hex 16)
security create-keychain -p "$own" "$keychain"
security set-keychain-settings -lut 21600 "$keychain"
security unlock-keychain -p "$own" "$keychain"
security import "$p12" -k "$keychain" -f pkcs12 -P "$PASSWORD" -T /usr/bin/codesign -T /usr/bin/security \
  || die "IOS_CERTIFICATE cannot be imported: it is no .p12 or IOS_CERTIFICATE_PASSWORD is wrong."
security set-key-partition-list -S apple-tool:,apple: -k "$own" "$keychain" > /dev/null
# shellcheck disable=SC2046
security list-keychains -d user -s "$keychain" $(security list-keychains -d user | tr -d '"')

# Without -v, so that an expired certificate is still listed and named as such below.
identities=$(security find-identity -p codesigning "$keychain")
name=$(printf '%s\n' "$identities" | sed -nE 's/.*"((Apple Development|iPhone Developer):[^"]*)".*/\1/p' | head -n 1)
[ -n "$name" ] || die "IOS_CERTIFICATE holds no Apple Development certificate with its private key."
security find-certificate -c "$name" -p "$keychain" > "$pem"

node scripts/ios-certificate.mjs check "$pem"
