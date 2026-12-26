# 100 — Agent (phase 10)

## Purpose

Talk to the model over serial and let it use tools: parse its tool calls,
run a few in-memory tools, feed results back, and finish the turn. One tool
call working end to end is the bar.

## Scope

In: the serial chat loop, tool-call parsing in the model's output format,
the tool registry, and three in-memory tools (clock, calculator, memo).
Out: networking, files, disks (rule 2 of `000-rules.md`), and any tool with
side effects outside the process.

## Interface

- `crates/agent`:
  - `chat::run(transport, model)` — read lines from the serial transport,
    stream the reply out, detect and execute tool calls.
  - `tools::Tool` trait — `name`, `description`, `run(args) -> String`.
  - The tool-call wire format follows the model's chat template and tool
    schema from the GGUF metadata; the exact format is quoted in the note
    with its source (model card or template text).

## Acceptance

1. A chat session over serial (in QEMU: serial to stdio) completes a turn
   with streamed text.
2. A prompt that should trigger a tool call produces a parsed call, the
   tool runs, and the result is fed back into the next generation.
3. The end-to-end test uses a fixed prompt and a recorded model output so
   it is deterministic.

## Sources

- The model's chat template and tool schema, from the GGUF metadata of the
  pinned model file.
- Phase 9 spec for the generate loop.