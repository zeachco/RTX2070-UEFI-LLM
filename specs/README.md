# Specs

This project is spec-driven. Every feature has a spec file in this directory
before or together with its code. A spec defines what a feature is; the code
must match the spec, and a spec change is part of every feature change.

## File numbering

- `000-rules.md` — the rules every agent follows, and the workstreams.
- `001-lab.md` and up — one file per phase, numbered by the phase from the
  project plan. A phase that grows several independent features gets extra
  files (`041-gsp-rpc.md`, `042-gsp-channels.md`, ...).

## Spec format

Every spec has these sections, in this order:

1. **Purpose** — one or two sentences. Why the feature exists.
2. **Scope** — what is in, what is out.
3. **Dependencies** — phases and specs this feature builds on.
4. **Interface** — the functions, types, and data the code exposes or reads.
   Names only; no implementation.
5. **Acceptance** — how a test or a run proves the feature works. Every
   acceptance item maps to a test or a documented QEMU/hardware run.
6. **Sources** — the file, spec, or document every constant and structure
   came from. No guessed values (see `000-rules.md`).

## Rules for specs

- Write or update the spec in the same change as the code it describes.
- Keep specs as definitions. Progress, history, and open questions live in
  `docs/notes/`, not here.
- Cite the source for every register offset, structure layout, and firmware
  interface. A spec line without a source is a bug.
- If code and spec disagree, the spec wins until the spec is changed.