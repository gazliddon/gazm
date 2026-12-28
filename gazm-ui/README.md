# Gazm workbench

The native client builds independently to keep GPUI out of the command line tool's dependency tree. On Apple Silicon use `cargo run -- /path/to/Dropzone 0820` from this directory. The directory needs project.toml and game.bin. For a local macOS app run `sh package.sh /path/to/parent` with a Dropzone directory inside that parent. The bundle uses GPUI 0.2.2 with Metal runtime shaders.

Click an address row to select it, or an operand to navigate. G accepts a hex address or symbol, R names an address, semicolon edits a comment, and Command-Z restores the previous project text. Return follows an operand and Escape goes back. Edits are saved to project.toml. Use gazm-analysis to regenerate the source. Reopen after external project edits.
