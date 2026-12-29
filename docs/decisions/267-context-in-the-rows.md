# 2026-12-29 A row says when its context is large, the tooltip what it used

- A row of the sidebar shows the size of its context only from 120,000 tokens on, in amber, and from 200,000 on in red. Below that nothing stands there.
- The tooltip always has the context, says when Claude's prompt cache is cold after a pause of 55 minutes, and about how many percent of the 5-hour and the 7-day limit of the account the workspace used.
- The percentages are an estimate, as no CLI says what a session takes from a limit: the turns of all sessions of an account on this computer are weighed by list prices, and each workspace gets its part of what the account has used. Use on other computers or in the browser is spread over the sessions here.

Why: long chats with a large context and single tasks that ran away used most of the limits, and that showed only afterwards. The row has little room and should stay calm (#232), so it speaks up only when there is something to do.
