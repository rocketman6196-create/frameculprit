# Announcement drafts

Drafts for when 1.0.0 is out and the beta tables in [BETA-TESTING.md](../BETA-TESTING.md) have results. Replace
everything in `[brackets]` before posting.

**Read each community's rules the day you post.** Most subreddits limit self-promotion (often to a share of your
posts, or to a weekly thread), and some ban it outright: r/buildapc, for example, isn't a place to announce your
own software, so ask there only if the mods allow it, or skip it. Posting from an account that only promotes
FrameCulprit tends to get removed. Answer comments for the first few hours; that matters more than the post.

Be exact about what's been tested: name only the hardware and games someone has run it on.

- [reddit-pcgaming.md](reddit-pcgaming.md): launch post (also fits r/pcmasterrace's self-promotion rules if it
  allows them that week)
- [discord.md](discord.md): short post for Discord servers and a pinned message for your own
- [beta-call.md](beta-call.md): asking for testers before launch (AMD, Intel, laptops, Windows 10)
- [launch-video/](launch-video/): the vertical launch video (1080 x 1920, 34 s, no music) for Shorts, Reels and
  TikTok. `node docs/announce/launch-video/render.mjs` draws [video.html](launch-video/video.html) frame by frame
  in headless Edge and encodes it with ffmpeg into `frameculprit-launch-vertical.mp4` beside it (not in git).
  Change the words, timings or pictures in `video.html`, then run it again.
