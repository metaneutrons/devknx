# macOS app updates

The notarized ARM64 `devknx.app` supports macOS 12 or newer and embeds Sparkle
2.10.0. The standalone CLI archive and Homebrew formula do not contain
Sparkle. The feed is `https://updates.metaneutrons.cc/devknx/appcast.xml`,
published by [release-hub](https://github.com/metaneutrons/release-hub).

The candidate job downloads a SHA-256-pinned Sparkle distribution and embeds
its framework. The release job signs the nested helpers and outer app,
notarizes and staples it. The `sign-update` job signs that exact `.app.zip` with
the dedicated Sparkle Ed25519 key, verifies the signature against the app's
`SUPublicEDKey`, rejects a corrupted-byte probe and adds the signature to the
release as `<archive>.edsig`.

After promotion `request-sparkle` asks the hub to announce the version. The hub
checks the attestation, signature and app, then compares the public GitHub
release asset with the verified bytes. Only the feed is written to R2.
The job checks both feed addresses, the exact versioned GitHub URL and
signature, and the download after redirects. Keep published assets available
at their original URLs for clients with cached feeds.
A failed request is repeated by rerunning the job.

Versions up to 0.5.x read `https://devknx.metaneutrons.cc/appcast.xml`. That
address has to keep leading to the current feed for as long as such copies are
installed.

The protected `release-sparkle` GitHub environment accepts only `v*` tags and
contains `SPARKLE_ED_PRIVATE_KEY`, the original Sparkle-exported base64 seed.
Never commit it. The key is backed up offline and must remain available for
future updates of installed versions. Key rotation requires a separately
qualified transition release.
