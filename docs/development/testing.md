# Testing

Run what covers your change. The commands are for PowerShell, from the root of the repository.

| Change in | Command | Needs |
| --- | --- | --- |
| Preparation, pipeline list, program maker | `cargo test --locked -p hustler-prepare -p hustler-game` | |
| Input | `cargo test --locked -p hustler-input` | |
| Sound | `cargo test --locked -p hustler-sound` | |
| Renderer, engine threads, system layer | `cargo test --locked -p hustler-pc --lib <filter> -- --test-threads=1` | A graphics card for the tests that make a device |
| Shader translators | `cargo test --locked -p larp-shader -p larp-shader-rays` | |
| Launcher | `.\scripts\check.ps1 -Scope Launcher` | Node.js and pnpm |
| Shared crates and the earlier renderer | `.\scripts\check.ps1 -Scope Runtime` | |
| Package script | `python -m unittest discover -s scripts/tests -p "test_package_viceh.py"` | Python 3.11 |
| Other Python scripts | `python -m unittest discover -s scripts/tests -p "test_*.py"` | Python 3.11 |
| Linux files | `bash linux/tests/launcher.sh`, `python3 -m unittest discover -s linux/tests` | Linux |

`--test-threads=1` keeps the tests apart: some measure the memory of the whole PC or need fixed addresses.

`check.ps1` without a scope runs Runtime and Launcher. Look at the number of tests that ran: a filter that matches nothing also passes.

## Before a pull request

These need no game, no account and no CI. The first run downloads the packages of Rust and Node.js.

1. Run the rows above that fit your change, or `.\scripts\check.ps1` for all of Runtime and Launcher.
2. `git diff --check dev...` finds stray spaces and conflict marks.
3. Save the text of the pull request to a file and run `python scripts/check_pr.py body.md`. It looks for the [AI disclosure](../../CONTRIBUTING.md#ai-disclosure).

| Workflow in `.github/workflows` | The same on your PC |
| --- | --- |
| `check.yml`, Windows | `.\scripts\tests\build-release.ps1`, then `.\scripts\check.ps1` |
| `linux.yml`, Linux | The row for Linux files above, and the launcher's `pnpm test` and `cargo test --locked` |
| `pull-request.yml` | `scripts/check_pr.py` and the tests of the Python scripts |

A forge runs these only where it has runners and they are switched on. A pull request without a CI result is not a failed one.

## What a test does not show

- Tests without a graphics card say nothing about the picture. For the renderer, start the game and look at the scene the change is about.
- Validation or a pipeline that compiles shows that the driver accepts a program, not that it draws the right thing.
- A test on one card says nothing about another. Name the card and the driver.

## A new test

Write a test that fails without the change. Prefer one that keeps its worth: lost data, wrong order, a refused file. Use clocks and events the test controls, not waiting times. No test may need files of the game. Use made-up data.

For a change a player sees, go through it by hand: keyboard, focus, the next start, and a long translation. For saves, use a copy.
