# Notice

Gradient Native розповсюджується за ліцензією **GNU General Public License v3.0 only** (див. [LICENSE](LICENSE)).

## Сторонній код

- **`core/`** — форк монорепозиторію [Modrinth](https://github.com/modrinth/code). Ядро лаунчера `packages/app-lib` (theseus) і пов’язаний код Modrinth App ліцензовані за GPL-3.0-only (© Rinth, Inc. та учасники). Окремі файли всередині `core/` можуть мати інші ліцензії: див. `COPYING.md` у відповідних каталогах.
- Брендинг Modrinth (логотип, назви, графіка) не є частиною ліцензії GPL і не використовується в Gradient Native. Gradient не пов’язаний із Modrinth і не схвалений ним.
- **Horizon** ([horizon-rust/horizon](https://github.com/horizon-rust/horizon)) не входить у пакети Gradient: ядро завантажує його окремо з офіційних релізів після перевірки підпису.
- **Geologica** (`gpui/assets/fonts`) — шрифт за ліцензією SIL Open Font License 1.1, текст: `gpui/assets/fonts/Geologica-OFL.txt`.
- **Lucide** — іконки в оболонці `gpui/` за ліцензією ISC, текст: `gpui/assets/icons/lucide-LICENSE.txt`.

Залежності Rust, .NET і Swift мають власні ліцензії, вказані в їхніх пакетах.

## Вихідний код

Повний вихідний код кожного релізу доступний у репозиторії [xlanyleeet/gradient-launcher](https://github.com/xlanyleeet/gradient-launcher) за відповідним тегом `native-v*`.

Minecraft є торговою маркою Mojang Studios і Microsoft. Gradient Native не пов’язаний із Mojang чи Microsoft.
