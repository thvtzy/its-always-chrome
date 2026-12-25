# its-always-chrome

**Your computer is slow. This tells you why, in one sentence.**

![Terminal output: It's Chrome. Programs spent 31% of the last 10 seconds waiting for memory. Chrome uses 9.2 GB in 47 processes.](assets/demo.svg)

No graphs. No 300-row process table. One answer, the proof, and what to do about it.

Sometimes it isn't Chrome:

```text
It's not Chrome. It's Slack.
It's not Chrome. Your disk is full.
It's not Chrome. Your computer is too hot.
It's not Chrome. It's everything at once.
It's nothing. Not even Chrome.
```

## Run it

**Linux**
```sh
curl -L https://github.com/thvtzy/its-always-chrome/releases/latest/download/its-always-chrome-linux-x86_64.tar.gz | tar xz
./its-always-chrome
```

**Mac (Apple silicon)**
```sh
curl -L https://github.com/thvtzy/its-always-chrome/releases/latest/download/its-always-chrome-mac-arm64.tar.gz | tar xz
./its-always-chrome
```

**Windows:** download the zip from [Releases](https://github.com/thvtzy/its-always-chrome/releases/latest) and run it in a terminal.

**Have Rust?** `cargo install --git https://github.com/thvtzy/its-always-chrome`

## It was slow a second ago, and now it's fine

Of course it is. Leave this running and it will answer when it happens again:

```sh
its-always-chrome --wait
```

| Option | What it does |
|---|---|
| `--wait` | Keeps watching, and answers when it gets slow |
| `--seconds N` | How long to look, 1 to 60 (default 2) |
| `--json` | Everything it measured, for scripts |
| `--demo` | The example above |

## Is it rigged?

No. Chrome is only blamed when something is actually wrong **and** Chrome is the biggest cause. A big Chrome on a healthy computer gets "It's nothing."

| Answer | When |
|---|---|
| Memory | Less than 10% is available, or programs are stuck waiting for memory* |
| CPU | It is at least 70% busy. One app is blamed only if it causes 30% or more of that |
| Disk busy* | Programs are stuck waiting for the disk 15% of the time or more |
| Disk full | Less than 1 GB is left, or less than 3% and 5 GB |
| Too hot* | The CPU slowed itself down because of heat 25% of the time or more (Intel) |
| Held back* | The CPU is limited to 60% of its top speed or less |

\* Linux only. On Mac and Windows it checks CPU, memory and full disks.

All of an app's processes are added together. On Linux, memory they share is counted once where the system allows it. On Mac and Windows shared memory is counted more than once, so big multi-process apps look somewhat bigger than they are.

## Is it safe?

It only reads. It never closes, changes or sends anything, and it has no network code. The rules are all in [`src/diagnose.rs`](src/diagnose.rs).

It can't see slow internet, a busy graphics card, or one slow website.

## Got a wrong answer?

Open an issue with the output of `--json`. It contains the names of your running apps and scripts, so check it before you post it.

## License

MIT. Not affiliated with Google. Chrome is a trademark of Google LLC, and honestly a pretty good browser.
