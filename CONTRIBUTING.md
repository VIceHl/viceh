# Contributing to VIceH

The most useful contribution is a problem you can reproduce and a change someone else can verify. A good report, independent test or confirmation that a bug is fixed on the latest release can save as much review time as a patch.

## Before you write code

Search open issues and PRs. If someone has a fix, test it and share the result on that thread. Report bugs with the version, setup and minimum reproduction. Remove personal paths and identifying data from evidence. Never upload saves, proprietary game content, caches or unredacted dumps.

Small, obvious bug fixes can go straight to a PR. For larger changes, link the report or discussion. For new features, substantial design changes and platform support, agree on scope with a maintainer first and link that decision. A measured regression counts as a bug.

## One problem per PR

Include every part needed for that fix, including configuration, translations and recovery paths. Split unrelated cleanup. Credit the original author and link the source when adapting other work. Maintain attribution and license notices even if the original PR is replaced.

Branch from `dev` and open the PR against `dev`. `main` holds releases.

Use the [template](.github/pull_request_template.md) for drafts too. Give the steps that failed before, expected behavior, what you observed afterward and what remains untested. A passing test count alone leaves the reviewer guessing.

- For UI changes attach before and after screenshots, or a short recording for motion and timing. Keep these out of the repository.
- For graphics and performance give the GPU, driver, scene, settings, measurement method, and whether players have to prepare again. Distinguish a shader validation result from a visible fix.
- For crashes, input and saves give a reproduction and the negative case that must continue to work. Use synthetic save data.
- Run [targeted checks](docs/development/testing.md). Say which checks or hardware were unavailable.

## Before you open it

Run the checks on your PC. The forges may not run them for you, so say in the pull request which ones you ran. [Before a pull request](docs/development/testing.md#before-a-pull-request) has the commands.

## AI disclosure

Every pull request says whether AI was used, drafts too. Work with and without AI is equally welcome, and you answer for what you send either way.

Put an **AI disclosure** heading at the end of the text and write below it what is true for your change. One line can be enough:

```markdown
## AI disclosure

No AI used.
```

With AI, name the model and the tool, and what they did. If the tool does not show the model, the tool's name will do.

```markdown
## AI disclosure

- Code: MODEL via TOOL, from my own design
- Automated tests: `cargo test -p hustler-input`, passed
- Human verification: played for 20 minutes on an RTX 4070, map and menus
```

The lines and their names are up to you. Only write **human verification** for something a person did. A script or an agent that ran a test belongs under automated tests.

`python scripts/check_pr.py body.md` checks a saved text the way CI does. It only wants the heading and something below it.

Tested on AMD RDNA 4 (RX 9060 XT 16 GB). NVIDIA, Intel and other AMD cards are untested. [Requirements](docs/requirements.md) has the rest. Describe the tested part of a mixed change and name the hardware you could not verify.
