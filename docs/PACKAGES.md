# Projects and packages

## A project

```
be new hello          # be.toml, src/main.bex and .gitignore, in a new folder
be new --lib greet    # a library: src/lib.bex, with exports and no main, and tests/lib.test.bex
be init [--lib]       # the same in the current folder; keeps the files that exist
```

```
# be.toml
name = "hello"
version = "0.1.0"
entry = "src/main.bex"

[dependencies]
greet = "github:user/greet#semver:^1.2.0"
```

`be.toml` is a subset of TOML: one `key = "value"` per line and comments. Inside a project, `be run`, `be build`, `be check` and `be jit` need no file. A project whose entry is called `lib.bex` is a library: it can be checked, not run.

## Commands

| Command | |
|---|---|
| `be add <source>...`, `be get` | adds to `be.toml` and installs; asking again for a package gets its latest version |
| `be remove <name>...`, `be rm` | |
| `be install [--frozen]`, `be i` | installs what `be.toml` says, in the versions of `be.lock`; `--frozen` fails if the lock would change |
| `be update [name]...`, `be up` | moves to the latest versions that `be.toml` allows |
| `be list`, `be ls` | |

## Sources

| `be add` | In `be.toml` | |
|---|---|---|
| `user/repo` | `github:user/repo` | the latest commit of the default branch |
| `user/repo@^1.2.0` | `github:user/repo#semver:^1.2.0` | the highest tag `v1.2.3` in the range |
| `user/repo#main`, `user/repo@v1.2.0` | `github:user/repo#main` | a branch, a tag or a commit |
| `gitlab:group/repo`, `bitbucket:`, `codeberg:` | the same | |
| `https://host/repo.git`, `ssh://...`, `git@host:user/repo.git`, `git+file:///path` | the same | any git repository; a version goes after `#` |
| `https://host/package.tar.gz` | the same | an archive |
| `./folder`, `../folder` | relative to the project | used in place: a change is seen without installing |
| `name@<source>` | `name = "..."` | another name for the imports |

Ranges: `1.2.3`, `^1.2.0`, `~1.2.3`, `1.x`, `>=1.0.0 <2.0.0`, `*`. A pre-release is only chosen by a range that mentions one. There is no registry: a name alone is not a source.

## In the code

```
import { greet } from "greet"            // the entry file of the package
import * as extra from "greet/src/extra" // another file of the package
```

Names with `-` are fine in an import (`from "my-lib"`). A file of a package cannot import by path anything outside it.

## `be.lock` and the store

`be.lock` has the source, the commit and the SHA-256 of the files of each package, also of those that other packages ask for. Keep it in git. The files are in `~/.be/packages/<name>@<commit>` (`BE_HOME` replaces `~/.be`), shared by all projects. `be install` verifies them against the lock. Local folders are not verified.

- Nothing of a package is executed when it is installed.
- `be run`, `build` and `check` never use the network: a missing package says `run 'be install'`.
- Private repositories use the credentials that git already has; nothing is asked, and a URL with a password is refused.
- Each name has one version in a project. What the project asks for wins, then the first package that asks; a different version gives a warning. Two different repositories with the same name are an error, until the project chooses one.
- A package from git or an archive cannot depend on a local folder.

It needs `git`, and for archives `curl` and `tar`.

## Publishing a library

A git repository with `be.toml`, the entry file and a tag for each version:

```
be new --lib greet && cd greet
git init && git add . && git commit -m "greet 0.1.0" && git tag v0.1.0
git push --tags origin main
```

## Differences from Fogu

| Fogu | BÊ |
|---|---|
| a bare name comes from the Fogu server | there is no server: always a source |
| `file:` copies a folder, `link:` uses it in place | `./folder` is always used in place |
| a missing lock entry falls back to the newest version in the store | an error: the lock decides |
| `-g`, `audit`, `pm` | do not exist |
