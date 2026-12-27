#!/usr/bin/env bash
# The two Xcode steps of a TestFlight upload, after scripts/ios-signing.sh. Needs KEY, KEY_ID and ISSUER.
#   scripts/ios-build.sh archive <version> <build number>   writes $RUNNER_TEMP/app.xcarchive
#   scripts/ios-build.sh export <upload|export>             signs it for the App Store, and uploads it or not
set -euo pipefail
cd "$(dirname "$0")/../ios"

printf '%s' "$KEY" > "$RUNNER_TEMP/AuthKey.p8"
auth=(-allowProvisioningUpdates -authenticationKeyPath "$RUNNER_TEMP/AuthKey.p8"
  -authenticationKeyID "$KEY_ID" -authenticationKeyIssuerID "$ISSUER")

case "${1:-}" in
  archive)
    xcodegen generate
    xcodebuild archive -project Shellrunner.xcodeproj -scheme Shellrunner \
      -destination generic/platform=iOS -archivePath "$RUNNER_TEMP/app.xcarchive" \
      MARKETING_VERSION="$2" CURRENT_PROJECT_VERSION="$3" "${auth[@]}"
    ;;
  export)
    cp ExportOptions.plist "$RUNNER_TEMP/ExportOptions.plist"
    plutil -replace destination -string "$2" "$RUNNER_TEMP/ExportOptions.plist"
    xcodebuild -exportArchive -archivePath "$RUNNER_TEMP/app.xcarchive" \
      -exportOptionsPlist "$RUNNER_TEMP/ExportOptions.plist" -exportPath "$RUNNER_TEMP/export" "${auth[@]}"
    ;;
  *)
    echo "usage: scripts/ios-build.sh archive <version> <build> | export <upload|export>" >&2
    exit 2
    ;;
esac
