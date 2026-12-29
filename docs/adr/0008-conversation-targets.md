---
id: ADR-0008
title: "Conversation targets on Desktop"
status: draft
date: 2026-12-29
scope: [nuo-desktop]
---

# 0008. Conversation targets on Desktop

Proposed on 2026-12-29. Extends [thread navigation](0005-session-navigation.md)
and uses the durable rooms defined in Server ADR-0050.

## Context

A user can ask one agent to delegate work or address several agents in a
shared transcript. Only the latter requires a roster of speakers. The old
composer let users change the next thread's agent while looking at a live
conversation. That made it hard to tell who would receive the next message.

## Decision

Home owns one searchable target picker. Selecting an agent or a named group
changes the recipient and leaves the draft intact. The Nuo entry requests the
server default. A separate mode step would repeat a choice already expressed
by the target. The model, workspace, capabilities and permission controls
retain their existing owners. Standalone keeps its built-in chat.

Desktop stores the selected target, three recent choices and named room
templates in the desktop configuration. Each unique group name identifies
one local template. Renaming updates the selection and recents. No thread
holds a reference to a mutable template. Local plugins and local server
discovery have separate collections. A direct WebSocket connection keeps
its choices in memory until switching backends. This avoids reusing another
server's roster or saving credentials as collection keys. Read the previous
default agent once when loading an older configuration.

An open thread shows the server's identity and roster. Invitations use the
current agent as the first member of a new room or add a member to an existing
room. Desktop waits for the invitation result before accepting another send.
Invitations preserve the composer and leave saved groups alone. The server
resolves IDs, checks workspace requirements, persists membership, controls
turns and attributes messages. Child tasks remain part of execution.

## First message

1. Explicit Send freezes the roster, order, title and turn policy. Start a
   standard thread using the lead agent and keep the prompt on Desktop.
2. Match the subscription request, thread snapshot and subsequent Ready
   transition. Issue one validated, quoted room creation command.
3. Require the matching command acknowledgement and the server's room state.
   Compare ordered IDs, title, mode and turn limit. Server display names may
   differ from inventory labels.
4. Release the unchanged draft once. Keep edits for explicit submission.
   Rejection or a mismatched roster returns the draft to Home. Navigating
   away cancels automatic delivery. Restored threads never replay setup.

## Trade-offs

A second room protocol or plugin type would duplicate the existing room
controls. The two-step operation can leave an empty server thread after a
failure. Desktop hides empty history entries and never purges them on its
own. If a server stops responding, users can leave via New thread and retry.
An atomic create-with-roster request would need a negotiated Wire change.

A shared group directory would require server-side ownership, synchronization
and access control. Local templates cover reuse on one Desktop installation.
A large clickable heading made the recipient look like the primary action.
Placing both recipient and model in the bottom toolbar makes long names
compete for space. A separate bar above the composer adds distance between
the destination and the draft. Reserve one compact row inside the editor
above the message. Keep the Home illustration and heading stable.

## Identity and interaction

Home and the picker resolve labels and availability from the same agent
inventory and group templates. Only the avatar, name and chevron form
the recipient control. Keep the full accessible name and constrain hover
feedback to that control. Descriptions belong in search results. Show
availability warnings before sending. For groups, show up to three
member avatars in speaking order and a count of the remaining members.
The picker shows group size and member names.

Use the trigger bounds from the current workbench layout to anchor a
searchable panel. Keep geometry in the UI and recipient choices in state.
Size the scrolling area to the viewport and the unfiltered inventory so
typing cannot move the search field. Keep group creation and discovery
outside the scrolling list. An outside click dismisses the panel without
activating the control underneath. Escape and selection return focus to
the draft. Enter selects a unique enabled match for a nonempty search.
Selection never sends a message.

Use a dedicated dialog for creating or editing a roster. Back returns to
the chooser. A live thread opens participant management instead, where
inviting an agent requires an explicit action.

Reuse the verified catalog image cache for admitted agent IDs in the managed
runtime. Opening Home never requests artwork over the network. A missing
image, a client connection or an unavailable texture uses an initial with
the same color as the speaker in the transcript. The default assistant
keeps the Nuo artwork. An icon conveys no authority to run a plugin.

Connection inventory supplies display names keyed by connection and model
ID. The composer keeps the complete route in its tooltip and sends the
original identifiers. Labels and images are ephemeral and backend-scoped.

## Verification

Run the Desktop suite and the native preview. With a matching adjacent
debug server, run the isolated IPC test below. It checks real inventory,
quoted names, the server's membership event and acknowledgement, and stops
at the outgoing prompt so no model credentials or requests are needed.

```sh
cargo test --locked group_draft_waits_for_real_server_membership -- --ignored
```
