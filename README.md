# horoshop-mcp

Неофіційний [MCP](https://modelcontextprotocol.io/)-сервер для магазинів на [Хорошопі](https://horoshop.ua/). Ви пишете Claude, ChatGPT чи Codex звичайними словами, а ШІ працює із замовленнями, товарами, SEO і дизайном магазину.

[![Версія](https://img.shields.io/github/v/release/iliyalazarevwork-art/horoshop-mcp?label=версія&color=5b3df5)](https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest) [![Ліцензія MIT](https://img.shields.io/badge/ліцензія-MIT-5b3df5)](LICENSE)

[Встановлення](docs/install.md) · [Усі операції](docs/operations.md) · [Права і безпека](docs/security.md) · [Зміни](CHANGELOG.md)

<picture>
  <source media="(max-width: 600px)" srcset="docs/images/chat-phone.webp">
  <img src="docs/images/chat.webp" alt="Приклад на тестовому магазині: людина просить зелену кнопку «Купити», ШІ показує план, після згоди кнопка на сайті стає зеленою">
</picture>

## Швидкий старт

Потрібні адреса магазину, логін і пароль адміністратора. Для ШІ краще [створити окремого](docs/install.md#створіть-адміністратора): в адмінці «Налаштування → Адміни → + Додати».

Далі виберіть свою ШІ-програму.

### Claude Desktop

Потрібна програма [Claude](https://claude.com/download) для macOS або Windows і ваш обліковий запис у ній. Термінал не потрібен.

1. Завантажте **[horoshop-mcp.mcpb](https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/horoshop-mcp.mcpb)** і відкрийте файл. Якщо він не відкрився, перетягніть його у вікно Claude.
2. Натисніть **Install**. Впишіть адресу магазину, логін і пароль. Щоб Claude нічого не змінював, увімкніть «Тільки читати».
3. [Перевірте підключення](#перевірте-підключення).

### Claude Code, Codex, ChatGPT та інші

**1. Встановіть програму і додайте магазин.** macOS і Linux:

```bash
curl -fsSL https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/install.sh | sh
~/.local/bin/horoshop-mcp login
```

Windows, у PowerShell:

```powershell
irm https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/install.ps1 | iex
& "$env:LOCALAPPDATA\Programs\horoshop-mcp\horoshop-mcp.exe" login
```

Відкриється сторінка на вашому компʼютері. Впишіть там адресу магазину, логін і пароль та виберіть, що може робити ШІ. Маєте кілька магазинів? Виконайте `login` для кожного.

**2. Підключіть свою ШІ-програму:**

<details open>
<summary><b>Claude Code</b></summary>

macOS і Linux:

```bash
claude mcp add --scope user horoshop -- ~/.local/bin/horoshop-mcp
```

Windows:

```powershell
claude mcp add --scope user horoshop -- "$env:LOCALAPPDATA\Programs\horoshop-mcp\horoshop-mcp.exe"
```

</details>

<details>
<summary><b>Codex</b></summary>

macOS і Linux:

```bash
codex mcp add horoshop --env HOROSHOP_TOOLS=compact -- ~/.local/bin/horoshop-mcp
```

Windows:

```powershell
codex mcp add horoshop --env HOROSHOP_TOOLS=compact -- "$env:LOCALAPPDATA\Programs\horoshop-mcp\horoshop-mcp.exe"
```

</details>

<details>
<summary><b>ChatGPT на компʼютері</b></summary>

1. Дізнайтеся повний шлях до програми. macOS і Linux:

   ```bash
   echo ~/.local/bin/horoshop-mcp
   ```

   Windows:

   ```powershell
   echo "$env:LOCALAPPDATA\Programs\horoshop-mcp\horoshop-mcp.exe"
   ```

2. У ChatGPT відкрийте **Settings → MCP servers → Add server**. Виберіть **STDIO**.
3. Заповніть поля: **Name** `horoshop`, **Command to launch** ваш шлях, **Arguments** `--tools=compact`.
4. Натисніть **Save**, потім **Restart**.

ChatGPT у браузері не підійде: він не запускає програм на вашому компʼютері.

</details>

<details>
<summary><b>Cursor (тепер Grok Build), VS Code, Gemini CLI та інші</b></summary>

Команда `connect` покаже готовий текст для вашої ШІ-програми. macOS і Linux:

```bash
~/.local/bin/horoshop-mcp connect
```

Windows:

```powershell
& "$env:LOCALAPPDATA\Programs\horoshop-mcp\horoshop-mcp.exe" connect
```

[Куди його вставити](docs/install.md#програми-з-файлом-json)

</details>

### Перевірте підключення

Відкрийте новий чат і напишіть:

```text
Перевір доступ до мого магазину і покажи 5 останніх замовлень
```

ШІ попросить дозвіл на інструмент магазину. Погодьтеся. Якщо все гаразд, ви побачите таблицю замовлень.

Щось пішло не так? [Знайдіть свою помилку](docs/install.md#якщо-щось-не-працює).

## Що можна попросити

| Про що | Наприклад |
|---|---|
| Замовлення | «Порівняй продажі за листопад і жовтень» |
| Товари | «Підніми ціни на всі сукні на 5 %» |
| SEO | «Заповни title і description для категорії „Сукні“» |
| Редиректи | «Зроби 301-редиректи з цього списку» |
| Дизайн | «Постав три банери в ряд: чохли, кабелі, зарядки» |
| Фіди | «Увімкни фід для Rozetka» |
| Блог | «Напиши статтю, як доглядати за шовком» |

Усього понад 130 операцій: [повний список](docs/operations.md), [приклади дизайну і банерів](docs/design.md).

<a id="what-the-ai-may-do"></a>

## Що може робити ШІ

- **Ви вирішуєте, що дозволено.** Тільки читати, змінювати чи видаляти: для всього магазину, одного розділу чи одного інструмента.
- **Спочатку план.** Сервер дає ШІ план «було → стане» і просить показати його вам. Після збереження перевіряє результат.
- **Пароль лишається на вашому компʼютері.** Сервер не показує його ШІ.
- **Старий дизайн можна повернути.** Скажіть «поверни, як було».

[Рівні, розділи, агенти і приклади правил](docs/security.md)

## Швидкість

Це одна програма на Rust. Node.js і Python їй не потрібні. Порівняння із сервером на Node.js, у якого такі самі інструменти:

| | horoshop-mcp | Сервер на Node.js |
|---|---:|---:|
| Запуск | 6 мс | 150 мс |
| Памʼять після запуску | 8 МБ | 93 МБ |
| Список інструментів для ШІ | 135 КБ | 320 КБ |

[Усі виміри](docs/speed.md)

## Документація

| Сторінка | Про що |
|---|---|
| [Встановлення](docs/install.md) | 25 програм, кілька магазинів, помилки, оновлення, перехід з іншого сервера |
| [Усі операції](docs/operations.md) | Що робить кожна операція і які має параметри |
| [Права і безпека](docs/security.md) | Рівні, розділи, агенти, захист магазину |
| [Дизайн і банери](docs/design.md) | Що ШІ змінює у вигляді магазину і як це повернути |
| [Налаштування](docs/settings.md) | Набори інструментів, командний рядок, змінні, файли |
| [Швидкість](docs/speed.md) | Усі виміри і як їх повторити |
| [Розробка](docs/developing.md) | Як додати операцію, англійською |

## Про проєкт

Це не продукт Хорошопу. Адмінка не має публічної документації, тож її внутрішні запити можуть змінитися без попередження. Нове завдання спершу спробуйте на тестовому магазині.

Знайшли помилку або маєте ідею? [Напишіть](https://github.com/iliyalazarevwork-art/horoshop-mcp/issues).

Автор: Ілля Лазарєв. Ліцензія [MIT](LICENSE). [Джерела й сторонні ліцензії](THIRD_PARTY_NOTICES.md).
