#!/usr/bin/env python3
"""Sign a notarized app ZIP for Sparkle and write the signature next to it.

The release hub publishes the update. It knows the public key only, so this is
the one place that can make installed apps accept a new version.
"""

import argparse
import base64
import os
from pathlib import Path
import plistlib
import re
import subprocess
import sys
import zipfile

APP = "devknx.app"
FEED = "https://updates.metaneutrons.cc/devknx/appcast.xml"
PUBLIC_KEY = "+MmdAm0kxYH9kJQdOMHIOpzexBiZuqXHMWO6rts7qAs="


class Refused(ValueError):
    """A reason that is safe to print."""


def require(condition, message):
    if not condition:
        raise Refused(message)


def read_app_info(archive):
    with zipfile.ZipFile(archive) as zipped:
        info = plistlib.loads(zipped.read(f"{APP}/Contents/Info.plist"))
        require(f"{APP}/Contents/Frameworks/Sparkle.framework/Versions/B/Sparkle"
                in zipped.namelist(), "the app ZIP lacks Sparkle.framework")
    return info


def check_app_info(info, version):
    for field, expected in (
        ("CFBundleIdentifier", "cc.metaneutrons.devknx"),
        ("CFBundleVersion", version),
        ("CFBundleShortVersionString", version),
        ("SUFeedURL", FEED),
        ("SUPublicEDKey", PUBLIC_KEY),
    ):
        require(info.get(field) == expected, f"unexpected {field}: {info.get(field)!r}")


def signature(archive, signer, private_text, public_text):
    from cryptography.exceptions import InvalidSignature
    from cryptography.hazmat.primitives import serialization
    from cryptography.hazmat.primitives.asymmetric.ed25519 import (
        Ed25519PrivateKey, Ed25519PublicKey)

    seed = base64.b64decode(private_text, validate=True)
    require(len(seed) == 32, "Sparkle key must use the 32-byte seed format")
    private = Ed25519PrivateKey.from_private_bytes(seed)
    public = private.public_key().public_bytes(
        encoding=serialization.Encoding.Raw, format=serialization.PublicFormat.Raw)
    require(base64.b64encode(public).decode() == public_text,
            "release key does not match the app's public key")
    signed = subprocess.run(
        [str(signer), "-p", "--ed-key-file", "-", str(archive)],
        input=private_text.encode(), capture_output=True, timeout=120, check=False)
    # Sparkle may echo malformed key material on error. Do not print its output.
    require(signed.returncode == 0, "Sparkle signer rejected the release key")
    value = signed.stdout.decode("ascii").strip()
    signature_bytes = base64.b64decode(value, validate=True)
    require(len(signature_bytes) == 64, "Sparkle signer returned an invalid signature")
    payload = archive.read_bytes()
    require(0 < len(payload) <= 512 * 1024 * 1024,
            "app archive exceeds the release size limit")
    Ed25519PublicKey.from_public_bytes(public).verify(signature_bytes, payload)
    try:
        Ed25519PublicKey.from_public_bytes(public).verify(
            signature_bytes, bytes([payload[0] ^ 1]) + payload[1:])
    except InvalidSignature:
        pass
    else:
        raise Refused("a corrupted archive passed signature verification")
    return value


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path, required=True)
    parser.add_argument("--signer", type=Path, required=True)
    parser.add_argument("--version", required=True)
    args = parser.parse_args()
    require(re.fullmatch(r"\d+\.\d+\.\d+", args.version), "stable SemVer required")
    check_app_info(read_app_info(args.archive), args.version)
    signed = signature(args.archive, args.signer,
                       os.environ["SPARKLE_ED_PRIVATE_KEY"].strip(), PUBLIC_KEY)
    args.archive.with_name(args.archive.name + ".edsig").write_text(
        signed + "\n", encoding="ascii")


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        # Neither the signer diagnostics nor environment variables are safe to log.
        reason = f": {error}" if isinstance(error, Refused) else ""
        print(f"update signing failed ({type(error).__name__}){reason}", file=sys.stderr)
        sys.exit(1)
