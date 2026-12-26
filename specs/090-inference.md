# 090 — Inference (phase 9)

## Purpose

Run Qwen3.5-9B (Q4_K_M, text only) end to end: load the model, tokenize,
run every layer, sample, and produce text that matches llama.cpp on the
same prompt and seed.

## Scope

In: the GGUF parser (`crates/gguf`), tokenizer, KV cache, the Qwen3.5
layer stack, and the generate loop. Prototype on Linux first; the bare
metal target reuses the same crates. Out: tool calling (phase 10),
multi-modal, audio.

## Memory budget

8 GB VRAM is tight. Context starts at 2K and grows to at most 4K; the KV
cache size is computed from the context length and the model's head config
before any layer runs, and the budget is checked against the recorded VRAM
size.

## Interface

- `crates/gguf`:
  - A small hand-written `Read` trait in the crate, mirroring
    `core::io::Read` (which is still unstable on the pinned stable
    toolchain). The parser API takes this trait. When `core_io` stabilises,
    the trait becomes an alias and the API does not change.
  - `GgufFile::open(reader) -> GgufFile` — header, endianness, version.
  - `GgufFile::metadata() -> &Metadata` — key/value pairs (architecture,
    layer count, head config, rope params, tokenizer, chat template).
  - `GgufFile::tensor_info(name) -> Option<TensorInfo>` — name, shape,
    type, offset.
  - `GgufFile::tensor_data(info) -> &[u8]` — raw bytes, no copy.
- `crates/infer`:
  - `Model::load(gguf, backend) -> Model`.
  - `Tokenizer::from_metadata(meta) -> Tokenizer`.
  - `Model::generate(prompt, sampler) -> Stream<Token>`.
  - `KvCache` sized per the memory budget above.

## Acceptance

1. The GGUF parser reads a real Qwen3.5 GGUF header, metadata, and tensor
   table; unit tests cover synthetic files and one real file (the real file
   stays out of the repository; the test names its path).
2. Tokenizer round-trips the model's vocabulary; encode/decode tests on
   fixed strings.
3. Logits of the first forward pass match llama.cpp within the tolerance
   named in the kernel notes.
4. Generated text for a fixed prompt and seed matches llama.cpp's output.

## Sources

- GGUF format documentation (ggml repo, `gguf.md`); the parser follows it,
  every field cited there.
- llama.cpp (MIT) as the behavioural reference; re-implemented, not copied.
- Qwen3.5 model card for architecture specifics.