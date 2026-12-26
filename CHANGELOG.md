# Зміни

## 0.3.1

Виправлення для Windows і нова інструкція. На macOS, Linux і в Claude Desktop програма працює так само, як 0.3.0: оновлювати її там не обовʼязково.

Виправлено:

- **`horoshop-mcp connect` у Windows** пише `--` у лапках. Раніше PowerShell міг забрати `--` собі, і команда з `--agent` завершувалася помилкою `unknown option`
- **Встановлення у Windows** більше не залежить від модулів PowerShell. Раніше воно могло зупинитися на розпакуванні архіву

Документація:

- **README починається зі [швидкого старту](https://github.com/iliyalazarevwork-art/horoshop-mcp#швидкий-старт)**: від встановлення до першої відповіді про ваш магазин
- **Команди для PowerShell** додано всюди, де вони інші. Команди встановлення й підключення перевірено на macOS, Linux і Windows
- **Окремі сторінки**: [права і безпека](https://github.com/iliyalazarevwork-art/horoshop-mcp/blob/main/docs/security.md), [дизайн](https://github.com/iliyalazarevwork-art/horoshop-mcp/blob/main/docs/design.md), [налаштування](https://github.com/iliyalazarevwork-art/horoshop-mcp/blob/main/docs/settings.md), [швидкість](https://github.com/iliyalazarevwork-art/horoshop-mcp/blob/main/docs/speed.md)

### Встановити або оновити

**Claude Desktop**: завантажте `horoshop-mcp.mcpb` нижче і відкрийте. Це один файл для macOS і Windows.

**macOS і Linux**:

```bash
curl -fsSL https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/install.sh | sh
```

**Windows**, у PowerShell:

```powershell
irm https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/install.ps1 | iex
```

Потім перезапустіть ШІ-програму. [Інструкція для 25 програм](https://github.com/iliyalazarevwork-art/horoshop-mcp/blob/main/docs/install.md).

## 0.3.0

ШІ змінює весь вигляд магазину: готові дизайни, кожне налаштування, порядок блоків, банери.

- **Налаштування дизайну за словами.** `horoshop_admin_design_options` знаходить потрібне серед 418 налаштувань («колір кнопки купити»), показує значення зараз і дозволені значення. `horoshop_admin_design_set` приймає повні шляхи в `values`
- **Блоки сторінок.** `horoshop_admin_design_blocks` показує, що де стоїть на компʼютері й на телефоні. `horoshop_admin_design_block_move` пересуває, ховає і показує блок
- **Готові дизайни.** `horoshop_admin_design_gallery` шукає серед понад 400 дизайнів Хорошопу, `horoshop_admin_design_apply` встановлює вибраний. Банери магазину лишаються. Скасування повертає і налаштування, і банери
- **Банери.** `horoshop_admin_banners` показує місця і те, що в них стоїть. `horoshop_admin_banner_create` і `horoshop_admin_banner_update` пишуть тексти й кнопки поверх картинки або кольору, задають порядок, сторінки й рядок над шапкою. `horoshop_admin_banner_place_set` робить ряд на 2, 3 або 4 банери
- **Документація українською**: README, інструкція для 24 програм і список усіх операцій

Виправлено:

- **Перевантажений магазин.** Коли запитів багато, Хорошоп відповідає «забагато запитів». Раніше виклик тоді завершувався помилкою. Тепер сервер чекає кілька секунд і повторює
- **Скасування зміни дизайну** повертає лише те, чого торкнулася ця зміна. Раніше воно могло скасувати й пізнішу зміну в тому самому списку блоків

### Встановити або оновити

**Claude Desktop**: завантажте `horoshop-mcp.mcpb` нижче і відкрийте. Це один файл для macOS і Windows.

**macOS і Linux**:

```bash
curl -fsSL https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/install.sh | sh
```

**Windows**, у PowerShell:

```powershell
irm https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/install.ps1 | iex
```

Потім перезапустіть ШІ-програму. [Інструкція для 24 програм](https://github.com/iliyalazarevwork-art/horoshop-mcp/blob/main/docs/install.md).

## 0.2.0

Ви вирішуєте, що може робити кожен ШІ: в усьому магазині, в розділі або одним інструментом. Наприклад, агент, який робить усе, але ніколи не змінює замовлень:

```bash
horoshop-mcp agent support full,orders:read
horoshop-mcp connect --agent support
```

- **Пʼять рівнів**: `off`, `read`, `write-only`, `write` (змінює, але нічого не видаляє), `full` (ще й видаляє)
- **Три місця**: весь магазин, розділ (`orders:read`), інструмент (`admin_order_update:off`, `*_delete:off`)
- **Агенти.** Кожен ШІ працює під своїм імʼям і зі своїми правами: `--agent support`
- **Сторінка з усіма правами**: `horoshop-mcp agents`. Те саме в терміналі: `horoshop-mcp agent` і `horoshop-mcp access`
- Нове правило діє з наступного виклику. Щоб дати більше прав, людина відповідає «yes» у терміналі
- ШІ не бачить закритого інструмента. Універсальні інструменти підкоряються тим самим правилам
- **Сторінка `horoshop-mcp login` і Claude Desktop питають**, що може робити ШІ
- **Спосіб оплати замовлення** можна змінити: `paymentType` у `horoshop_admin_order_update`

Виправлено:

- **Банери лишаються ввімкненими після скасування зміни дизайну.** У 0.1.0 `horoshop_admin_design_rollback` користувався скасуванням з адмінки. Воно вимикає всі банери й додає порожні. Тепер сервер сам записує старі значення. Якщо ви запускали цей інструмент у 0.1.0, перевірте свої банери
- **Попередження про фото.** Хорошоп видаляє старі фото товару, коли імпорт приносить нові. Тепер план про це попереджає, а з рівнем `write` такий імпорт заборонений
- За номером запису вже не можна потрапити в інший розділ адмінки, а зміна одного запису не зачіпає інший
- Три інструменти, які запускають будь-яку операцію, тепер кажуть, що можуть видаляти. За цією позначкою ШІ-програми питають людину

Магазин, який ви додали раніше, зберігає всі права (`full`). Щоб обмежити його, виконайте `horoshop-mcp access <магазин> read`. [Як працюють права](https://github.com/iliyalazarevwork-art/horoshop-mcp#що-може-робити-ші).

## 0.1.0

Перший випуск: понад 120 операцій магазину на [Хорошопі](https://horoshop.ua/) для Claude, Cursor, Codex та інших ШІ-програм.

- Замовлення, товари, категорії, SEO, редиректи, фіди маркетплейсів, дизайн і налаштування
- План перед зміною, перевірка після неї
- Одна програма без Node.js і Python. Запускається за кілька мілісекунд
