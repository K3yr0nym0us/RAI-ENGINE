# User steps: project and assistant

## Scenes
"Scenes" accordion → "Create new scene" → name it. "Clear scene" empties it.

## Save and open
"Save project (Ctrl+S)" in the top bar; the first time asks for a name and creates a folder in the projects directory (Documents/RAI-ENGINE/Projects by default). Autosave starts after that first save. Open projects with "Existing project" in the launcher (the directory can be changed there). Scripts can be edited externally; a save fails if the same file changed in both places (reopen the project).

## Git
"Git status" accordion: tick files, write a message, "Commit"; "Push" asks for the repository address the first time. Save first; needs Git with user.name and user.email.

## Build the game
"Build game" (top bar, right) → platform and output folder → "Build installer". Only the current platform (Windows or Linux) can be built. Includes unsaved changes without touching the project; progress shows as [Build] lines.

## Updates
Stable channel by default; beta: start the launcher with the environment variable RAI_UPDATE_CHANNEL=beta. Updates apply after the editor closes.

## The assistant (RAI-AGENT)
- Click the mascot (bottom right) to open or close the chat; drag it anywhere. Enter sends.
- Type /models to change model; changing it (or cancelling a reply) restarts the conversation.
- Drag the bubble edges to resize; its top icons collapse, clear and close.
- The mascot's gear opens settings: the OpenCode Go token (Connect/Disconnect) and "Connect OpenCode account". After the browser login the account row shows Connected on its own. Free models need no account. RAI-AGENT uses the OpenCode CLI installed on your system; if it is missing, settings and chat ask you to install OpenCode (https://opencode.ai) and reopen the editor.
- It can only read docs/ai, act through the editor's MCP tools and browse the web with Playwright when you ask it to. The first browser call in a task asks your permission ("Yes, allow" or "Reject"); once allowed, it lasts for the rest of the task. It works in the background: you can keep sending messages while it runs, and it can delegate independent tasks to background subagents. It can aim its own inspection camera (shown per agent as a colored frustum in edit mode) for offscreen screenshots without moving your editor or game camera; the first camera or screenshot call in a task asks your approval in the permission card, and once allowed that permission lasts for the rest of the task. No access to your disk or a shell.
