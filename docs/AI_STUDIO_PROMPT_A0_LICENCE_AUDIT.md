# Prompt A0 for Google AI Studio: licence audit of image-text models (run before Prompt A)

Paste the block below into Google AI Studio (Gemini) with "Grounding with Google Search" switched ON.
The result is research, not legal advice. Check the final candidate's LICENSE and model card yourself.

```text
ROLE
You are an open-source licence reviewer and ML engineer. Research with live sources; do not answer from memory.

CONTEXT
"Folio" is a commercial-use desktop photo library (Tauri/Rust, runs fully offline). I want an optional, separately
downloaded feature: search photos with plain words ("beach", "birthday cake", in English and ideally French) and
optional automatic tags. Models run locally through ONNX Runtime (Rust crate ort) on macOS Apple Silicon and
Windows x64. Photos never leave the machine.

LICENCE RULES
- Allowed for code AND model weights AND any required data files (tokenizer, label lists): MIT, Apache-2.0, BSD, ISC.
  LGPL only if dynamically linked or run as a separate process.
- NOT allowed: GPL/AGPL, CC-BY-NC or any non-commercial / research-only / "academic" licence, custom licences that
  restrict commercial use or redistribution, gated models that forbid redistributing the weights in an app download.
- Redistribution matters: Folio would download the weights from a host (for example Hugging Face) or ship a mirror.
  State whether redistribution is permitted and what attribution/notice text is required.
- Quote the licence name and give the primary-source URL (repo LICENSE file, Hugging Face model card). If you cannot
  verify something, write "UNVERIFIED". Do not guess.

TASK
1. For EACH candidate below, give a table row with: model/variant, code licence, weights licence, training-data
   licensing concerns (and whether they affect commercial use of the weights), tokenizer licence, official ONNX
   files available (link) or a verified export route, file sizes (fp32 / fp16 / int8), languages supported,
   embedding dimension, input resolution, and a verdict: YES / NO / UNVERIFIED for commercial redistribution in
   an app. Candidates (add others you find that are better):
   - OpenAI CLIP (ViT-B/32, ViT-B/16)
   - OpenCLIP / LAION models (say which checkpoints are fine and which training sets are a concern)
   - Google SigLIP and SigLIP 2 (base sizes), and any ONNX conversions of them
   - Apple MobileCLIP and MobileCLIP2 (check the WEIGHTS licence separately from the code licence)
   - Multilingual options (multilingual CLIP, mSigLIP / SigLIP 2 multilingual, XLM-R based CLIP, others)
   - Small image-tagging models with a permissive licence (RAM / Tag2Text style, others)
   - Any other small, permissively licensed image-text model released in 2025-2026
2. Check the runtime side too: ONNX Runtime licence, and the licence/availability of the CoreML (macOS) and
   DirectML (Windows) execution providers for use in a redistributed desktop app.
3. Rank the models that pass: by accuracy on everyday family photos, size, French support, speed on CPU.
   Give your single recommended model + quantisation, a runner-up, and a one-paragraph reason.
4. List every attribution/notice string Folio would need to show (an "Open source licences" screen), as ready
   to paste text.
5. List any residual legal risk in plain words, and what a careful company would do about it (for example ask a
   lawyer, contact the authors, choose another model).

OUTPUT FORMAT
Markdown. Start with a 6-line summary and the recommended model. Then the table, then the runtime check, ranking,
notice texts, residual risks, and a list of all sources with access dates. Separate verified facts (with a link) from
your own judgement.
```

After this, run Prompt A in `AI_STUDIO_PROMPTS.md`, and add the chosen model to it ("Use model X; skip the licence
audit step").
