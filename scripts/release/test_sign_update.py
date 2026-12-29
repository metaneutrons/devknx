"""Offline positive and counter-probes for the update signature."""

import importlib.util
from pathlib import Path
import plistlib
import unittest


SPEC = importlib.util.spec_from_file_location(
    "sign_update", Path(__file__).with_name("sign-update.py"))
SIGN = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(SIGN)
PLIST = Path(__file__).parents[2] / "resources/Info.plist"


class AppInfoTests(unittest.TestCase):
    def info(self):
        info = plistlib.loads(PLIST.read_bytes())
        info.update(CFBundleVersion="1.2.3", CFBundleShortVersionString="1.2.3")
        return info

    def test_the_checked_in_app_names_the_expected_feed_and_key(self):
        SIGN.check_app_info(self.info(), "1.2.3")

    def test_every_deviation_is_refused(self):
        for field in ("CFBundleIdentifier", "CFBundleVersion",
                      "CFBundleShortVersionString", "SUFeedURL", "SUPublicEDKey"):
            info = self.info()
            info[field] = "other"
            with self.subTest(field), self.assertRaisesRegex(SIGN.Refused, field):
                SIGN.check_app_info(info, "1.2.3")
            del info[field]
            with self.subTest(field), self.assertRaisesRegex(SIGN.Refused, field):
                SIGN.check_app_info(info, "1.2.3")


if __name__ == "__main__":
    unittest.main()
