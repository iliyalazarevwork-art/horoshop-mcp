# Встановлення

Найкоротший шлях: [швидкий старт](../README.md#швидкий-старт). Тут інструкції для всіх ШІ-програм, помилки й оновлення.

- [Створіть адміністратора](#створіть-адміністратора)
- [Claude Desktop](#claude-desktop): один файл, без термінала
- [Встановіть програму](#встановіть-програму): потрібно для всіх інших ШІ-програм
- [ChatGPT на компʼютері](#chatgpt-на-компʼютері)
- [Програми з командою](#програми-з-командою): Claude Code, Codex, Gemini CLI, Qwen Code, OpenCode, Cline CLI, GitHub Copilot CLI
- [Програми з файлом JSON](#програми-з-файлом-json): Cursor (тепер Grok Build), VS Code, Windsurf, Kiro, Warp, LM Studio, Cline, JetBrains та інші
- [Програми зі своїм форматом](#програми-зі-своїм-форматом): Zed, Kilo Code, Goose, Hermes, Amp, Crush
- [Перевірте підключення](#перевірте-підключення)
- [Агенти зі своїми правами](#агенти-зі-своїми-правами)
- [Кілька магазинів](#кілька-магазинів)
- [Перехід з іншого сервера](#перехід-з-іншого-сервера)
- [Якщо щось не працює](#якщо-щось-не-працює)
- [Оновлення і видалення](#оновлення-і-видалення)

## Створіть адміністратора

Сервер входить у магазин як адміністратор. Окремого легко вимкнути, і його дії не змішуються з вашими.

1. В адмінці магазину відкрийте «Налаштування → Адміни» і натисніть «+ Додати».
2. Впишіть «Логін» і «Email». Біля «Пароль» натисніть «Змінити пароль?» і впишіть пароль.
3. «Роль» лишіть `owner`. Натисніть «Зберегти».

У ШІ-програму впишіть саме «Логін», а не email.

## Claude Desktop

1. Завантажте [horoshop-mcp.mcpb](https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/horoshop-mcp.mcpb). Це один файл для macOS і Windows.
2. Відкрийте його подвійним кліком. Якщо він не відкрився, перетягніть його у вікно Claude.
3. Натисніть **Install** і заповніть поля.
4. [Перевірте підключення](#перевірте-підключення).

| Поле | Що вписати |
|---|---|
| Адреса магазину | Наприклад, `myshop.com.ua` |
| Логін адміністратора | «Логін» з картки адміністратора, не email |
| Пароль | Claude тримає його в захищеному сховищі системи |
| Тільки читати | Увімкніть, щоб Claude нічого не змінював у магазині |
| Точні права | Можна лишити порожнім. З правилом `full,orders:read` Claude робить усе, але замовлень не змінює. [Усі правила](security.md) |

Щоб змінити ці поля, відкрийте **Settings → Desktop app → Manage** біля Extensions і натисніть «Магазин на Хорошопі».

Одне розширення працює з одним магазином. [Як підключити кілька](#кілька-магазинів).

<a id="install-the-program"></a>

## Встановіть програму

**1. Встановіть.** macOS і Linux:

```bash
curl -fsSL https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/install.sh | sh
```

Windows, у PowerShell:

```powershell
irm https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/install.ps1 | iex
```

Команда додає один файл у `~/.local/bin` (Windows: `%LOCALAPPDATA%\Programs\horoshop-mcp`) і більше нічого не змінює. Скрипт можна спершу прочитати: [install.sh](../packaging/install.sh), [install.ps1](../packaging/install.ps1).

**2. Додайте магазин.** macOS і Linux:

```bash
~/.local/bin/horoshop-mcp login
```

Windows, у PowerShell:

```powershell
& "$env:LOCALAPPDATA\Programs\horoshop-mcp\horoshop-mcp.exe" login
```

Відкриється сторінка на вашому компʼютері. Впишіть там адресу магазину, логін і пароль та виберіть, що може робити ШІ.

**3. Перевірте доступ.** Замість `login` напишіть `doctor`. Він увійде в магазин і покаже результат:

```text
myshop https://myshop.com.ua
  Access of the AI: read
  ✅ Public API  421 ms
  ✅ Admin panel 194 ms, role owner
```

**4. Підключіть ШІ-програму.** Знайдіть її нижче. Або замість `login` напишіть `connect`: він покаже налаштування, вже з повним шляхом.

### Повний шлях

Якщо термінал каже, що не знає `horoshop-mcp`, пишіть замість назви повний шлях:

- macOS і Linux: `~/.local/bin/horoshop-mcp`
- Windows, у PowerShell: `& "$env:LOCALAPPDATA\Programs\horoshop-mcp\horoshop-mcp.exe"`

### Інші способи встановити

Візьміть архів для своєї системи з [останнього релізу](https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest) або зберіть програму самі. З [Rust](https://rustup.rs/) це близько трьох хвилин:

```bash
cargo install --locked --git https://github.com/iliyalazarevwork-art/horoshop-mcp
```

## ChatGPT на компʼютері

Спочатку [встановіть програму](#встановіть-програму) і додайте магазин.

1. Дізнайтеся повний шлях до програми. macOS і Linux:

   ```bash
   echo ~/.local/bin/horoshop-mcp
   ```

   Windows, у PowerShell:

   ```powershell
   echo "$env:LOCALAPPDATA\Programs\horoshop-mcp\horoshop-mcp.exe"
   ```

2. У ChatGPT відкрийте **Settings → MCP servers → Add server**. Виберіть **STDIO**.
3. Заповніть поля: **Name** `horoshop`, **Command to launch** ваш шлях, **Arguments** `--tools=compact`.
4. Натисніть **Save**, потім **Restart**.

ChatGPT і Codex мають [спільні налаштування](https://learn.chatgpt.com/docs/extend/mcp?surface=app). Якщо ви вже підключили Codex, перезапустіть ChatGPT. MCP доступний на тарифах [Plus, Pro, Business, Enterprise і Edu](https://learn.chatgpt.com/codex/pricing).

ChatGPT у браузері не підійде: він не запускає програм на вашому компʼютері.

## Програми з командою

Виконайте один рядок у терміналі. macOS і Linux:

```bash
claude mcp add --scope user horoshop -- ~/.local/bin/horoshop-mcp
codex mcp add horoshop --env HOROSHOP_TOOLS=compact -- ~/.local/bin/horoshop-mcp
gemini mcp add --scope user horoshop ~/.local/bin/horoshop-mcp -- --tools compact
qwen mcp add --scope user horoshop ~/.local/bin/horoshop-mcp -- --tools compact
opencode mcp add horoshop -- ~/.local/bin/horoshop-mcp --tools compact
cline mcp add horoshop --yes -- ~/.local/bin/horoshop-mcp --tools compact
copilot mcp add horoshop -- ~/.local/bin/horoshop-mcp --tools compact
```

Windows, у PowerShell:

```powershell
claude mcp add --scope user horoshop -- "$env:LOCALAPPDATA\Programs\horoshop-mcp\horoshop-mcp.exe"
codex mcp add horoshop --env HOROSHOP_TOOLS=compact -- "$env:LOCALAPPDATA\Programs\horoshop-mcp\horoshop-mcp.exe"
gemini mcp add --scope user horoshop "$env:LOCALAPPDATA\Programs\horoshop-mcp\horoshop-mcp.exe" "--" --tools compact
qwen mcp add --scope user horoshop "$env:LOCALAPPDATA\Programs\horoshop-mcp\horoshop-mcp.exe" "--" --tools compact
opencode mcp add horoshop "--" "$env:LOCALAPPDATA\Programs\horoshop-mcp\horoshop-mcp.exe" --tools compact
cline mcp add horoshop --yes "--" "$env:LOCALAPPDATA\Programs\horoshop-mcp\horoshop-mcp.exe" --tools compact
copilot mcp add horoshop "--" "$env:LOCALAPPDATA\Programs\horoshop-mcp\horoshop-mcp.exe" --tools compact
```

Лапки навколо `--` потрібні: без них PowerShell губить опції `--tools compact`.

Документація цих програм, у тому самому порядку: [Claude Code](https://code.claude.com/docs/en/mcp), [Codex](https://learn.chatgpt.com/docs/extend/mcp?surface=cli), [Gemini CLI](https://github.com/google-gemini/gemini-cli/blob/main/docs/tools/mcp-server.md), [Qwen Code](https://github.com/QwenLM/qwen-code/blob/main/docs/users/features/mcp.md), [OpenCode](https://opencode.ai/docs/mcp-servers), [Cline CLI](https://docs.cline.bot/mcp/mcp-overview), [GitHub Copilot CLI](https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/add-mcp-servers).

OpenCode 2 додає сервер лише до поточного проєкту. Для всіх проєктів поставте `--global` перед `--`.

З `compact` ШІ бачить 3 інструменти, через які доступна кожна операція. Без цієї опції ШІ отримує на початку кожного чату весь список, понад 130 інструментів. Claude підвантажує інструменти за потреби, йому ця опція не потрібна.

## Програми з файлом JSON

Вставте це у файл своєї програми. Якщо у файлі вже є `mcpServers`, додайте лише рядок з `horoshop`.

```json
{
  "mcpServers": {
    "horoshop": { "command": "/full/path/horoshop-mcp", "args": ["--tools", "compact"] }
  }
}
```

Замість `/full/path/horoshop-mcp` потрібен ваш шлях. Команда `connect` покаже цей самий текст уже зі шляхом. У Windows кожен `\` у файлі JSON пишеться як `\\`.

| Програма | Де |
|---|---|
| [Grok Build, раніше Cursor](https://docs.grok.com/build/agents-window/mcp) | `~/.cursor/mcp.json`, для одного проєкту `.cursor/mcp.json`. Додайте в рядок `"type": "stdio"` |
| [VS Code з Copilot](https://code.visualstudio.com/docs/agent-customization/mcp-servers) | `~/.copilot/mcp-config.json`. Додайте в рядок `"type": "stdio"` і `"tools": ["*"]`. Або виконайте «MCP: Add Server» і виберіть Copilot Global |
| [Windsurf, тепер Devin Desktop](https://docs.devin.ai/desktop/cascade/mcp) | `~/.config/devin/mcp_config.json`, у Windows `%APPDATA%\devin\mcp_config.json` |
| [Kiro](https://kiro.dev/docs/mcp/configuration/) | `~/.kiro/settings/mcp.json`, для одного проєкту `.kiro/settings/mcp.json` |
| [Warp](https://docs.warp.dev/agent-platform/capabilities/mcp/) | Settings, Agents, MCP servers, Add. Або `~/.warp/.mcp.json` |
| [Cline](https://docs.cline.bot/mcp/mcp-overview) | MCP Servers, Configure, Configure MCP Servers |
| [LM Studio](https://lmstudio.ai/docs/app/mcp) | Program, Install, Edit mcp.json |
| [JetBrains AI Assistant](https://www.jetbrains.com/help/ai-assistant/mcp.html) | Settings, Tools, AI Assistant, Model Context Protocol (MCP), Add |
| [Continue](https://docs.continue.dev/customize/deep-dives/mcp) | Новий файл `.continue/mcpServers/horoshop.json` у проєкті |
| [AnythingLLM](https://docs.anythingllm.com/mcp-compatibility/desktop) | `plugins/anythingllm_mcp_servers.json` у папці сховища програми, потім Refresh на сторінці Agent Skills |
| [Jan](https://docs.jan.ai/desktop/mcp) | Settings, MCP Servers, +. Замість JSON там окремі поля. Шлях впишіть у Command, а `--tools compact` в Arguments |
| [Claude Desktop](https://modelcontextprotocol.io/docs/develop/connect-local-servers) вручну, для кількох магазинів | Settings, Developer, Edit Config. Той самий рядок, але без `args`. Закрийте Claude повністю і запустіть знову |

## Програми зі своїм форматом

[Zed](https://zed.dev/docs/ai/mcp), у `settings.json`:

```json
{
  "context_servers": {
    "horoshop": { "command": "/full/path/horoshop-mcp", "args": ["--tools", "compact"], "env": {} }
  }
}
```

[Kilo Code](https://kilo.ai/docs/automate/mcp/using-in-kilo-code), у `~/.config/kilo/kilo.jsonc`:

```json
{
  "mcp": {
    "horoshop": { "type": "local", "command": ["/full/path/horoshop-mcp", "--tools", "compact"], "enabled": true }
  }
}
```

[Amp](https://github.com/sourcegraph/amp-examples-and-guides/blob/main/guides/mcp/amp-mcp-setup-guide.md), у `~/.config/amp/settings.json` (Windows: `%APPDATA%\amp\settings.json`):

```json
{
  "amp.mcpServers": {
    "horoshop": { "command": "/full/path/horoshop-mcp", "args": ["--tools", "compact"] }
  }
}
```

[Goose](https://goose-docs.ai/docs/getting-started/using-extensions), у `~/.config/goose/config.yaml`:

```yaml
extensions:
  horoshop:
    name: horoshop
    type: stdio
    cmd: /full/path/horoshop-mcp
    args: [--tools, compact]
    enabled: true
    timeout: 300
```

[Hermes Agent](https://hermes-agent.nousresearch.com/docs/user-guide/features/mcp), у `~/.hermes/config.yaml`:

```yaml
mcp_servers:
  horoshop:
    command: /full/path/horoshop-mcp
    args: [--tools, compact]
```

[Crush](https://crush.charm.land/integrations/mcps), у `~/.config/crush/crushrc`:

```bash
mcp add horoshop --command /full/path/horoshop-mcp --env HOROSHOP_TOOLS compact
```

[Codex](https://learn.chatgpt.com/docs/extend/mcp?surface=cli) без його команди, у `~/.codex/config.toml`:

```toml
[mcp_servers.horoshop]
command = "/full/path/horoshop-mcp"
args = ["--tools", "compact"]
```

Вашої програми тут немає? Підійде будь-яка програма, що підтримує MCP через stdio. Їй потрібна лише команда: повний шлях до `horoshop-mcp`.

## Перевірте підключення

Відкрийте новий чат і напишіть:

```text
Перевір доступ до мого магазину і покажи 5 останніх замовлень
```

ШІ попросить дозвіл на інструмент магазину. Погодьтеся. Якщо все гаразд, ви побачите таблицю замовлень.

ШІ не бачить магазину? Подивіться, чи підключено сервер:

| ШІ-програма | Де видно |
|---|---|
| Claude Desktop | **Settings → Desktop app → Manage** біля Extensions. «Магазин на Хорошопі» має бути увімкнено |
| Claude Code | `claude mcp list` у терміналі або `/mcp` у чаті |
| Codex | `codex mcp list` у терміналі або `/mcp` у чаті |
| ChatGPT на компʼютері | `/mcp` у полі для повідомлення |

## Агенти зі своїми правами

Один `horoshop-mcp` обслуговує кількох агентів. Кожен агент має своє імʼя, свої права і свій рядок у налаштуваннях.

```bash
~/.local/bin/horoshop-mcp agent support full,orders:read
~/.local/bin/horoshop-mcp connect --agent support
```

Перша команда створює агента, який не змінює замовлень. Друга показує його налаштування. Скопіюйте їх.

Рядок агента відрізняється від звичайного назвою сервера і `--agent support`. macOS і Linux:

```bash
claude mcp add --scope user horoshop-support -- ~/.local/bin/horoshop-mcp --agent support
```

Windows, у PowerShell:

```powershell
claude mcp add --scope user horoshop-support "--" "$env:LOCALAPPDATA\Programs\horoshop-mcp\horoshop-mcp.exe" --agent support
```

- `horoshop-mcp agents` відкриває сторінку з правами всіх агентів на кожен інструмент.
- `horoshop-mcp doctor --agent support` перевіряє, що бачить цей агент.
- Не лишайте в тій самій ШІ-програмі звичайний рядок `horoshop`: через нього ШІ працюватиме без обмежень.
- Агент, якого ніхто не створив, не запускається.

[Як написати правило](security.md#приклади-правил).

## Кілька магазинів

Виконайте `login` для кожного магазину. Кожному дайте коротке імʼя. Рядок у ШІ-програмі не змінюється: один сервер працює з усіма магазинами.

У чаті називайте магазин: «Порівняй продажі myshop і second-shop за листопад».

Розширення для Claude Desktop працює з одним магазином. Для кількох [встановіть програму](#встановіть-програму) і впишіть її в Claude Desktop вручну. Це останній рядок таблиці [програм з файлом JSON](#програми-з-файлом-json).

## Перехід з іншого сервера

Назви інструментів і параметрів такі самі, як у [horoshop-mcp від IgorShutko](https://github.com/IgorShutko/horoshop-mcp) (118 інструментів) та [horoshop-mcp-server від narkov](https://github.com/narkov/horoshop-mcp-server) (7 інструментів). Змініть команду в налаштуваннях програми, а промпти лишіть як є. Відповіді тут коротші.

## Якщо щось не працює

Почніть з `doctor`: він перевіряє налаштування і доступ до кожного магазину. macOS і Linux:

```bash
~/.local/bin/horoshop-mcp doctor
```

Windows, у PowerShell:

```powershell
& "$env:LOCALAPPDATA\Programs\horoshop-mcp\horoshop-mcp.exe" doctor
```

| Що ви бачите | Що зробити |
|---|---|
| ШІ каже, що не має доступу до магазину | Закрийте ШІ-програму повністю, запустіть знову і відкрийте новий чат. [Подивіться, чи підключено сервер](#перевірте-підключення) |
| `did not accept the login` | Логін або пароль неправильний. Потрібен «Логін» адміністратора, а не email |
| `There is no store yet` | Виконайте `login`, щоб додати магазин |
| Програма не знаходить `horoshop-mcp` | Вкажіть повний шлях. Його покаже `connect` |
| `command not found` у терміналі після встановлення | Папки `~/.local/bin` немає у вашому `PATH`. Пишіть [повний шлях](#повний-шлях) або додайте папку |
| macOS каже, що не може перевірити розробника | Так буває з архівом, який ви завантажили в браузері. Виконайте `xattr -d com.apple.quarantine /full/path/horoshop-mcp` |
| Windows SmartScreen зупиняє програму | Причина та сама. Візьміть команду для PowerShell. Або натисніть «Докладніше» і дозвольте запуск |
| «Api module is not available» | Попросіть підтримку Хорошопу ввімкнути публічний API. Операції адмінки працюють і без нього |
| Програма каже, що інструментів забагато | Додайте `--tools compact` |
| ШІ каже `denied` | Правило цього не дозволяє. У відповіді є це правило. `horoshop-mcp agents` показує і змінює правила. У Claude Desktop відкрийте сторінку розширення |

Не допомогло? [Напишіть](https://github.com/iliyalazarevwork-art/horoshop-mcp/issues), що показує `doctor`. Пароля там немає, але є адреса магазину.

## Оновлення і видалення

Щоб оновити, виконайте команду встановлення ще раз. Для Claude Desktop відкрийте новий файл `.mcpb`.

Щоб видалити, приберіть програму і дві папки: `~/.config/horoshop-mcp` з магазинами й агентами та `~/.cache/horoshop-mcp` із сесіями. У Windows: `%APPDATA%\horoshop-mcp` і `%LOCALAPPDATA%\horoshop-mcp`.
