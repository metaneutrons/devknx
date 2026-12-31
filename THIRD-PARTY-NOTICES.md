# Third-party notices

The GUI uses egui 0.38.0's default fonts. Its default font data embeds Hack
Regular and Ubuntu Light. It also embeds a small subset of emoji-icon-font for
egui's brand glyphs. The optional `monochrome_emoji_fonts` feature is disabled
in the release build, so Noto Emoji and the full emoji-icon-font are not
embedded.

| Embedded asset | Licence | Notice |
| --- | --- | --- |
| Hack Regular | MIT, with DejaVu and Bitstream Vera provenance | [Hack.txt](licenses/Hack.txt) |
| Ubuntu Light | Ubuntu Font Licence 1.0 | [UFL-1.0.txt](licenses/UFL-1.0.txt) |
| egui-icons subset of emoji-icon-font | MIT | [emoji-icon-font-MIT.txt](licenses/emoji-icon-font-MIT.txt) |
| Inter | SIL Open Font License 1.1 | [Inter-OFL.txt](licenses/Inter-OFL.txt) |
| Inter Mono 1.0.0-beta.2 | SIL Open Font License 1.1 | [InterMono-OFL.txt](licenses/InterMono-OFL.txt) |

The egui font assets and their licence declarations are from
`epaint_default_fonts` 0.38.0. Its package metadata also declares OFL-1.1 and
Ubuntu-font-1.0. The complete licence texts for Rust dependencies are generated
from `Cargo.lock` at release time and shipped as
`licenses/THIRD-PARTY-LICENSES.txt`. That file is intentionally not checked in.

The macOS application bundle includes Sparkle 2.10.0. Its complete licence,
including notices for bundled components, is in
`devknx.app/Contents/Resources/Sparkle-LICENSE`. Standalone CLI archives do not
include Sparkle.
