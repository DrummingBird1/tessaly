# Security policy

## Reporting a vulnerability

Please do **not** open a public issue for security problems. Report them
privately through GitHub's
[private vulnerability reporting](https://docs.github.com/en/code-security/security-advisories/guidance-on-reporting-and-writing-information-about-vulnerabilities/privately-reporting-a-security-vulnerability)
on this repository ("Security" tab, "Report a vulnerability").

Include what is affected, how to reproduce it and what impact you expect. You
will get an answer within 14 days. Fixes are released as soon as they are ready,
and reporters are credited unless they prefer otherwise.

## Scope

Tessaly is pre-alpha and has no supported release yet. Reports are still
welcome, especially for:

- memory safety problems in `unsafe` code,
- the WebAssembly scripting sandbox (once it exists), since it is meant to run
  untrusted mods,
- the asset loaders, since they parse files from untrusted sources.
