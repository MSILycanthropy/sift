# Glean

A terminal client for GitHub pull requests. Run it inside a repository to see
its pull requests, and open one to review it in [Sift](../sift).

`glean` opens the list of pull requests. `Tab` moves between its filters, `r`
reloads it, `o` opens the one under the cursor in the browser, and `Enter` opens
its diff in Sift, with Sift's keys. `q` comes back to the list.

`Enter` fetches the pull request's commits into the clone you're standing in,
over HTTPS with the token Glean signed in with. It adds objects and moves no
ref. Outside a clone of the repository there is nothing to fetch into, so only
`o` works there.

Early days: reviewing, commenting and merging are still to come.

## Usage

```bash
glean                            # open pull requests
glean --filter mine              # open, and yours
glean --filter review-requested  # waiting on your review
glean --filter drafts
glean --filter closed            # closed and merged
glean MSILycanthropy/sift        # another repository, from anywhere
```

Glean signs in with `GH_TOKEN` or `GITHUB_TOKEN` when either is set, and
otherwise with the token `gh auth token` prints.

Glean looks for the repository on the `upstream` remote first, then on
`origin`, so in a fork it shows the pull requests of the project you forked.

## Settings

Glean reads `~/.config/glean/config.toml`. Its own settings go at the top,
Sift's go under `[diff]` the way Sift's own file holds them, and `[keys]`
rebinds any command, Glean's or Sift's:

```toml
filter = "mine"            # what plain `glean` lists
refresh = 60               # seconds between refreshes, or 0 for never
labels = "dots"            # or "names", or "hidden"

[diff]
layout = "unified"

[keys]
next-hunk = ["]c", "F7"]
```

Every setting is also a flag, and a flag wins for that run.

## Requires

Rust stable (edition 2024) and git. Sift comes with it: both live in this
workspace.
