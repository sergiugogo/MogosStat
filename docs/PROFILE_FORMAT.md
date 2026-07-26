# App Profile Format

App profiles are the intelligence layer of Mogo's Stat: YAML files (one per app)
that map filesystem paths to applications and classify them. They live in
[`profiles/`](../profiles/) and are embedded into the app at build time.

## Minimal example

```yaml
app:
  name: "Google Chrome"
  id: "google-chrome"            # unique, kebab-case
  website: "https://www.google.com/chrome/"
  category: "browser"            # browser | ide | game-platform | creative |
                                 # communication | runtime | system
  description: "Google's Chromium-based web browser."

detection:                       # how to tell the app is installed
  registry_keys:
    - 'HKLM\SOFTWARE\Google\Chrome'
  paths:
    - '%PROGRAMFILES%/Google/Chrome'
  processes:
    - "chrome.exe"

paths:
  - pattern: '%LOCALAPPDATA%/Google/Chrome/User Data/*/Cache/**'
    classification: safe         # safe | caution | keep
    category: cache              # cache | temp | build | log | config | data | media | system
    description: "HTTP cache storing website assets for faster page loads."
    consequences: "Websites load slightly slower on first visit. No data loss."
    regeneration: "Automatically as you browse."
    typical_size: "200MB - 2GB"
    confidence: verified         # verified | community | inferred
    source: "https://chromium.googlesource.com/chromium/src/+/main/net/disk_cache/"
```

## Patterns

- Glob syntax with `/` separators. `*` does not cross a `/`; `**` does.
- Matching is **case-insensitive** (Windows semantics).
- `%VAR%` environment references are expanded at load time: `%TEMP%`,
  `%LOCALAPPDATA%`, `%APPDATA%`, `%USERPROFILE%`, `%PROGRAMFILES%`,
  `%PROGRAMFILES(X86)%`, `%PROGRAMDATA%`, `%SYSTEMROOT%`, or any other
  environment variable. If a variable doesn't exist on the machine, the rule
  is skipped (it never falls back to matching a literal `%VAR%` path).
- A pattern ending in `/**` also matches the base directory itself, so the
  whole folder gets classified, not just its contents.
- When multiple rules match a path, the **most specific** (longest) pattern
  wins; on a tie, the safest classification wins (`keep` > `caution` > `safe`).
- Files matching no rule at all are classified **keep** ("unknown"). This is a
  hard safety rule.

## Conditional rules

Broad patterns like `**/node_modules` would also match folders inside
installed applications, where the advice "reinstall with npm" is wrong. A
rule can therefore require filesystem context before it applies:

```yaml
- pattern: '**/node_modules'
  requires_sibling: 'package.json'   # parent dir must contain this entry
  ...
- pattern: '**/.venv'
  requires_child: 'pyvenv.cfg'       # matched dir must contain this entry
  ...
```

- `requires_sibling`: the matched node's parent directory must contain an
  entry with this name. Simple `*`/`?` globs are allowed (e.g. `*.*proj`).
- `requires_child`: the matched directory itself must contain the entry.
- When the condition fails, the rule is skipped and the next-best matching
  rule (or the unknown-keep default) applies. Conditions are checked against
  the live filesystem at classification time.

Every pattern that starts with `**/` must declare a condition unless its
directory name is distinctive (`.git`, `__pycache__`); the validation suite
enforces this (`broad_wildcard_rules_declare_context_conditions`).

## Templates and inheritance

Families of apps that share a layout (Chromium browsers, Electron apps) use a
template profile marked `template: true` whose patterns contain `${VAR}`
placeholders:

```yaml
# chromium-base.yaml
app: { name: "Chromium Base", id: "chromium-base", template: true }
paths:
  - pattern: '${DATA}/*/Cache/**'
    ...
```

An app inherits every template rule by supplying the variables:

```yaml
# edge.yaml
inherits:
  - from: chromium-base
    vars: { DATA: '%LOCALAPPDATA%/Microsoft/Edge/User Data' }
```

Templates are consumed at load time, they are never matched or shown directly.

## Field requirements by confidence level

| confidence | requirements |
|---|---|
| `verified`  | `source` link to official docs **or** a documented test per [SAFETY.md](SAFETY.md) |
| `community` | at least one user-confirmed report (link it in `source`) |
| `inferred`  | pattern-matched, unconfirmed, the UI displays a warning |

Every `safe` rule must have `consequences` and `regeneration` filled in; a
reviewer should be able to read the rule and know exactly what a user would
experience after deletion.
