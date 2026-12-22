# 2026-12-22 The user can start a further review, the fixer's changes are tested before the push, and a review that did not run says so

- One review per pull request runs by itself, as before. A further one starts only when the user sets the label `review-again`; it checks the current state and runs like the first, with one fixer. Agents are told nowhere to set the label.
- The fixer's changes are built and tested on Windows before they are pushed, on a runner without any secret. If the tests fail, the fixer gets one second turn; if they fail again, nothing is pushed and the comment names what failed.
- A review that does not run through leaves a comment with the reason and how to start it again. A full Claude limit is named only when the log says so.

Why: the fixer pushed Rust changes it had never compiled (its runner is Linux without `glib-2.0`), and once its own new test made the CI red. What came after the first review was never reviewed. A full limit showed only as a red job that the next push hid.

A label and not a comment or a manual run of the workflow, because those run in the context of `main`: code of a pull request could then write into the caches the release uses, and anyone may comment in a public repository. The tests are a job of their own and not a tool of the model, because the code they run could read the Claude token on the model's runner.

Replaces, in the entries of 2026-12-21 in the archive on one review per pull request (issues #86 and #96), only that there is never a further review, and that the fixer has a single turn.
