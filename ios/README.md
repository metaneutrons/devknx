# devknx for iPhone and iPad

The SwiftUI monitor runs on iOS and iPadOS 18 or later. Generate the local
project with XcodeGen, then open it in Xcode 27.3.

```sh
xcodegen generate --spec ios/project.yml
open ios/devknx.xcodeproj
```

Select a simulator and run the devknx scheme. **Explore the demo home** works
offline. The launch argument `--demo` opens that view directly. The signing
team and distribution profiles are left to the local developer.

## Connect to a KNX gateway

**KNX bus** opens a KNXnet/IP tunnel directly from the device. Enter the
gateway IPv4 address and UDP port (normally 3671) and grant local network
access. The gateway must have a free tunnel slot. The app uses the Rust
capture service, retries interrupted connections and never automatically
replays a write. Each session has a temporary SQLite store with the latest
5,000 telegrams. Closing the session removes the store. The five most recent
successful tunnel endpoints can be cleared on the connection screen.

For gateway discovery and multicast routing, obtain Apple's Multicast
Networking capability, enable the entitlement in the signed build and set
the Swift compilation condition KNX_MULTICAST. The normal unicast build
works without this capability. A router must support tunnelling for the
unicast connection to work.

## Watch a remote session

Choose **Remote**. Bonjour lists HTTPS endpoints advertised as
`_devknx._tcp` in the local domain. Only advertise a real TLS endpoint.
For example, on a Mac running a reverse proxy on port 443 with a trusted
certificate for the Mac's local hostname, run
`dns-sd -R "Building monitor" _devknx._tcp local. 443`.
The announcement lasts until the process exits. No tokens go into DNS.
Check the resolved host before entering a token. You can also enter a
hostname or HTTPS URL manually. The last successful URL is remembered.


The mobile client reads the existing daemon API. Keep the daemon listener
on loopback, set a bearer token with `devknx rest --enable --token-env NAME`,
and use an HTTPS reverse proxy with a trusted certificate. Allow only
authenticated GET requests for `/v1/sessions` and `/v1/captures` through the
proxy. Preserve the query string and Authorization header and forward the
loopback Host expected by the daemon. The built-in HTTP listener alone cannot
accept this client's HTTPS connection. See [REST setup](../docs/rest.md).

Enter the proxy base URL and token, select **Find sessions**, then open an
existing session. The app keeps the token in memory and rejects redirects.
It fetches pages of 500 telegrams from the earliest retained ID, catches up
and then polls at the configured interval while visible. The view holds the latest
5,000 rows. Search filters this window. Pause stops polling, and resuming
continues from the last ID. Tap a row for source, destination, DPT and cEMI.
The app does not start or stop daemon sessions. Bus commands are off by
default. To enable them for a single session, select **Allow bus commands
for this session** before opening it. This requires a separately authorized
proxy configuration allowing the required authenticated POST endpoints
under `/v1/operations/` (`read`, `preview`, `typed-write`). A loopback daemon
can treat proxied clients as local. Keep write access blocked at the proxy
unless those users are explicitly authorized to control the installation.
The client checks the preview again after confirmation and never automatically
retries a bus operation.

On a wide iPad, select a telegram to keep its details beside the list.
The monitor retries temporary network and server failures with a delay
that increases from 2 to 30 seconds. Pause suspends retries. Reconnection
continues from the last received cursor and warns about missing records.
Check the token or certificate manually for authentication or trust errors.

## Release and internal testing

CI runs the iOS Rust tests and archives an unsigned device build. Stable
release tags also build a signed IPA with Xcode 27.3, the iOS 27.3 SDK and
cargo-about notices. The iOS deployment target remains 18. The release tag
sets the marketing version. The build number is 100 plus the release workflow
run number so retries of one run refer to the same build.

The tag-only GitHub environment `app-store` provides `APPLE_TEAM_ID`,
`APPLE_API_KEY`, `APPLE_API_ISSUER`, `ASC_APP_ID` and `ASC_GROUP_ID` as
variables. Store the distribution identity and password in
`MAS_CERT_P12_BASE64` and `MAS_CERT_PASSWORD`, the App Store profile in
`IOS_PROVISIONING_PROFILE_BASE64` and the API key in
`APPLE_API_KEY_CONTENT` as secrets.

After staging succeeds, the workflow uploads to TestFlight, waits for a
valid build, adds it to the designated internal group and verifies testing
status. It does not submit the app for review. Retry the upload job on the
same workflow run to resume waiting after a timeout.
