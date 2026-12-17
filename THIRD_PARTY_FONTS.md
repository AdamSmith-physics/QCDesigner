# Third-party fonts

QCDesigner bundles the following fonts. Each is listed with its own licence. The licence text is kept verbatim next to the font files in `src/assets/fonts/`, or in `web/fonts/` for the web build's font.

| Font | Files | Source | Licence |
| --- | --- | --- | --- |
| New Computer Modern (LaTeX default serif, default figure font) | `src/assets/fonts/NewCM10-Regular.otf` | https://ctan.org/pkg/newcomputermodern (Antonis Tsolomitis) | GUST Font License 1.0 (`src/assets/fonts/NewCM-LICENSE.txt`) |
| New Computer Modern Sans (LaTeX default sans-serif) | `src/assets/fonts/NewCMSans10-Regular.otf` | https://ctan.org/pkg/newcomputermodern (Antonis Tsolomitis) | GUST Font License 1.0 (`src/assets/fonts/NewCM-LICENSE.txt`) |
| New Computer Modern Math | `src/assets/fonts/NewCMMath-Regular.otf` | Version 4.0 as bundled (from its name table), from the New Computer Modern family by Antonis Tsolomitis, https://ctan.org/pkg/newcomputermodern. The exact upstream snapshot is not recorded. | GUST Font License 1.0 (`src/assets/fonts/NewCM-LICENSE.txt`) |
| TeX Gyre Termes Math (Times-style math, selectable math font) | `src/assets/fonts/texgyretermes-math.otf` | Version 1.543, https://www.gust.org.pl/projects/e-foundry/tex-gyre (Bogusław Jackowski, Piotr Strzelczyk, Piotr Pianowski). Its Fraktur alphabet is excerpted from the Leipziger Fraktur replica by Peter Wiegel, used with the author's permission, and its sans-serif and Greek sans-serif symbols from TeX Gyre Heros. | GUST Font License (`src/assets/fonts/TeXGyre-LICENSE.txt`) |
| STIX Two Math (selectable math font) | `src/assets/fonts/STIXTwoMath-Regular.otf` | Version 2.12, https://github.com/stipub/stixfonts (STIX Fonts Project Authors; the STIX Two design by Tiro Typeworks, https://www.tiro.com). Unmodified. | SIL Open Font License 1.1 (`src/assets/fonts/STIXTwo-LICENSE.txt`) |
| TeX Gyre Heros (Helvetica-style) | `src/assets/fonts/texgyreheros-regular.otf` | https://www.gust.org.pl/projects/e-foundry/tex-gyre/heros (Bogusław Jackowski, Janusz M. Nowacki) | GUST Font License (`src/assets/fonts/TeXGyre-LICENSE.txt`) |
| TeX Gyre Termes (Times-style) | `src/assets/fonts/texgyretermes-regular.otf` | https://www.gust.org.pl/projects/e-foundry/tex-gyre/termes (Bogusław Jackowski, Janusz M. Nowacki) | GUST Font License (`src/assets/fonts/TeXGyre-LICENSE.txt`) |
| TeX Gyre Pagella (Palatino-style) | `src/assets/fonts/texgyrepagella-regular.otf` | https://www.gust.org.pl/projects/e-foundry/tex-gyre/pagella (Bogusław Jackowski, Janusz M. Nowacki, Piotr Pianowski, Piotr Strzelczyk; Vietnamese glyphs by Han The Thanh) | GUST Font License (`src/assets/fonts/TeXGyre-LICENSE.txt`) |
| Inter Regular | `src/assets/fonts/Inter-Regular.otf` | https://github.com/rsms/inter | SIL Open Font License 1.1 (`src/assets/fonts/Inter-LICENSE.txt`) |
| IBM Plex Sans Regular (web build only: stand-in for the system UI font) | `web/fonts/IBMPlexSans-Regular.ttf` | https://github.com/IBM/plex (IBM Corp.), copied unmodified from the gpui-component repository | SIL Open Font License 1.1 (`web/fonts/OFL.txt`, a combined notice that includes the IBM Plex copyright) |

The GUST Font License is an instance of the LaTeX Project Public License, version 1.3c (LPPL 1.3c, http://www.latex-project.org/lppl.txt). See https://www.gust.org.pl/projects/e-foundry/licenses.
`NewCM-LICENSE.txt` is GUST Font License version 1.0 (22 June 2009). `TeXGyre-LICENSE.txt` is the copy of the GUST Font License shipped with TeX Live 2025, which is the preliminary 2006 text of the same licence.
The full text of the SIL OFL 1.1 licence for Inter is in `src/assets/fonts/Inter-LICENSE.txt`.
`STIXTwo-LICENSE.txt` is the STIX Two copyright notice and the SIL OFL 1.1 text as shipped with the font in TeX Live 2025. The math fonts are used only for LaTeX labels, through Typst.

## Not bundled: Helvetica

Helvetica is a proprietary typeface and is not bundled. Figures can use it if it is installed on the machine, where it then appears in the Circuit settings font chooser. Check its licence before embedding it in a published PDF. The bundled TeX Gyre Heros is a metric-compatible, Helvetica-style alternative under the GUST Font License.

# Third-party icons

`src/assets/hand.svg` (the canvas hand tool) is the Lucide `hand` icon, https://lucide.dev, ISC licence (with the Feather MIT notice); the licence text is in `src/assets/LICENSE-LUCIDE.txt`. The other toolbar icons come from the `gpui-kit-assets` crate, which bundles Lucide under the same licence.
