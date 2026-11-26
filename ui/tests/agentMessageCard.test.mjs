import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { act, createElement } from "react";
import { AgentMessageCard } from "../src/components/AgentMessageCard.tsx";
import { ChatLinksContext } from "../src/components/ChatLinks.tsx";
import { m } from "../src/paraglide/messages.js";
import { render } from "./render.mjs";

const text = "Halve the learning rate before the next run.";
const opened = [];
const titles = { chat_tuning: "Tuning", chat_parent: "Ablations" };
const links = {
  chat: (id) => (titles[id] ? { title: titles[id], harness: "codex" } : undefined),
  onOpenChat: (id) => opened.push(id),
};
const card = (orx) =>
  createElement(ChatLinksContext, { value: links }, createElement(AgentMessageCard, { part: { id: "p", type: "text", text, orx } }));
const senderOf = (container) => container.querySelector(".agent-message > div > :first-child");

test("a message sent from the command line names the person who signed it, and opens no chat", async () => {
  const { container } = await render(card({ kind: "message", by: "Prof. Li" }));
  const sender = senderOf(container);
  assert.equal(sender.textContent, m.agent_message_from({ sender: "Prof. Li" }));
  assert.notEqual(sender.tagName, "BUTTON", "a person is a label, not a link");

  const preview = [...container.querySelectorAll("button")].find((button) => button.getAttribute("aria-expanded") === "false");
  await act(async () => preview.click());
  assert.ok(container.textContent.includes(text), container.textContent);
});

// The server's author test reads the same file.
const { sources } = JSON.parse(readFileSync(new URL("../../tests/contracts/chat-orx-sources.json", import.meta.url), "utf8"));

test("each stored orx source shipped writers produce names its sender", async () => {
  for (const { orx, sender } of sources) {
    const { container, unmount } = await render(card(orx));
    const named = sender === "orx" ? m.agent_message_openresearch() : sender.person ?? links.chat(sender.chat).title;
    assert.equal(senderOf(container).textContent, m.agent_message_from({ sender: named }), JSON.stringify(orx));
    await unmount();
  }
});

test("a message from another chat still names that chat and opens it", async () => {
  opened.length = 0;
  const { container } = await render(card({ kind: "message", from: "chat_tuning" }));
  const sender = senderOf(container);
  assert.equal(sender.textContent, m.agent_message_from({ sender: "Tuning" }));
  await act(async () => sender.click());
  assert.deepEqual(opened, ["chat_tuning"]);
});
