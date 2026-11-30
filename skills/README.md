# Install the SoDEX Skill

Install the matching `sodex` CLI version, add it to PATH and verify `sodex --version`. From the root of the source release or the unpacked `sodex-sdk` crate, install the Skill for Codex with these commands.

```sh
mkdir -p "$HOME/.agents/skills"
cp -R skills/sodex "$HOME/.agents/skills/"
```

For other agents, use their skill directory. Keep the reference files next to `SKILL.md` under `references/`.

Use the Skill for one-shot SoDEX queries, subscriptions, transaction previews and authorized submissions. For Rust integration it points to public APIs and examples from the SDK version used by the project. Try asking for the current testnet Spot order book without a wallet, or for a read-only ValueChain and Wealth workflow with the network specified.
