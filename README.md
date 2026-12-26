# yoink

`yoink` is a command-line tool that walks a directory tree, reads text files, and concatenates them into a single document suitable for pasting into LLM chats.

## Releases

Prebuilt binaries for Linux, Windows, and macOS are published on [GitHub Releases](https://github.com/andrew264/yoink/releases). Pick the archive that matches your OS and CPU architecture.


Extract the archive and put `yoink` on your `PATH`. On Windows, use `yoink.exe` from the zip.

## Install

From a clone of this repository:

```sh
cargo install --path .
```

## Usage

With no subcommand, `yoink` processes the given path (default: current directory), merges any saved profile for that directory with flags you pass on the command line, and copies the result to the clipboard unless you use `--out`.

### Subcommands


| Command               | Description                                                                             |
| --------------------- | --------------------------------------------------------------------------------------- |
| `yoink`               | Walk the tree, concatenate text files, send output to the clipboard or `--out`.         |
| `yoink manage [PATH]` | Open the terminal UI to manage profiles and directory bindings. `PATH` defaults to `.`. |


### Options (default `yoink` run)


| Short | Long               | Description                                                      |
| ----- | ------------------ | ---------------------------------------------------------------- |
|       | `PATH`             | Root directory to scan. Default: `.`                             |
| `-e`  | `--exclude`        | Comma-separated paths or globs to skip. More specific rules override broader `--include-only` rules; ties warn and exclude. |
| `-i`  | `--include-only`   | Comma-separated paths or globs to include. Overrides broader `--exclude` rules (e.g. `lib/utils` beats `lib/`), while more specific excludes still win. |
| `-H`  | `--include-hidden` | Comma-separated hidden paths or `*` globs to unhide; individual files and `*` globs force-override `--exclude`. |
|       | `--max-file-size`  | Maximum file size in bytes (default: 10485760).                  |
|       | `--depth`          | Maximum directory traversal depth.                               |
| `-c`  | `--strip-comments` | Strip comments and normalize whitespace in exported content.     |
| `-o`  | `--out`            | Write to file instead of clipboard (omit or '-' for stdout).     |
| `-p`  | `--profile`        | Use this profile by name, ignoring directory bindings.           |
|       | `--save-profile`   | Save current flag set as a named profile for this project path.  |
|       | `--bind-profile`   | Bind the resolved project path to an existing profile name.      |


## Contributing

Contributions are welcome.

1. Open an issue to describe a bug or propose a change, or comment on an existing issue.
2. Fork the repo, branch from `master`, and make changes.
3. Run `cargo fmt` and `cargo clippy` before opening a pr. Fix any warnings or errors introduced by your changes.
4. Open a pull request that explains what changed and why. Link related issues when applicable.

## License

Refer [LICENSE](LICENSE).