# tessaly_runtime

The game launcher of [Tessaly](https://github.com/solvaris-studio/tessaly),
an open-source game and application engine written in Rust. It runs,
packages and creates Tessaly games:

```sh
tessaly_runtime new my_game                         # a new game project
tessaly_runtime run my_game                         # run it
tessaly_runtime package my_game --out my_game-dist  # package it for players
```

`tessaly_runtime --help` lists the options, and the guide,
https://solvaris-studio.github.io/tessaly/guide/, explains how games are
made.

Tessaly is licensed under either of the MIT license (`LICENSE-MIT`) or the
Apache License 2.0 (`LICENSE-APACHE`), at your option.
`THIRD-PARTY-LICENSES.html` lists the licenses of the libraries built into
the program.
