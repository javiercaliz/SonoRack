// SonoRack · textos en inglés y selector de idioma.
// El español está escrito en index.html; acá va la traducción con las mismas claves data-i18n.
(function () {
  const EN = {
    "meta.title": "SonoRack · Practice and perfect your singing",
    "meta.description": "SonoRack is a free, portable vocal effects rack for Windows: reverb, delay, compressor and EQ in real time at 11 ms latency, a visual pitch tuner, backing tracks with pitch and tempo shift, and a recorder. No install.",

    "nav.practice": "Practice",
    "nav.effects": "Effects",
    "nav.start": "Get started",
    "nav.faq": "FAQ",

    "hero.title": "Practice and perfect your singing",
    "hero.lead": "A studio rack for your voice: hear yourself with reverb, delay and compression in real time with no lag, see live whether you're in tune, and rehearse over your own tracks. A single file, no install.",

    "hl.fx.t": "Real-time effects",
    "hl.fx": "Reverb, delay, compressor, EQ and more with just 11 ms of delay: hear yourself like on stage, with no echo.",
    "hl.tuner.t": "Visual tuner",
    "hl.tuner": "See whether you're sharp or flat, whether you hold the note, and how your vibrato moves.",
    "hl.port.t": "Portable",
    "hl.port": "A single 9 MB file: no install, no account, no drivers. It even runs from a USB stick.",
    "hero.tagline": "No DAW, no plugins, no setup: <b>just open it and sing.</b>",
    "hero.download": "Free download for Windows",
    "hero.github": "View on GitHub",
    "hero.fine": "Windows 10 &amp; 11 · No install · 100% free",

    "practice.eyebrow": "Practice and improve",
    "practice.title": "Pitch, tracks and recording in one window",

    "tuner.title": "Visual tuner",
    "tuner.text": "Watch your voice as you sing: the note you're hitting, whether you're <b>sharp</b> or <b>flat</b> and by how much, plus a line tracing your pitch over the last few seconds across note lanes.",
    "tuner.li1": "See whether you reach the note, hold it, or drop off at the end of a phrase.",
    "tuner.li2": "The needle follows the center of your vibrato, not every wobble: a steady, accurate reading.",
    "tuner.li3": "<b class=\"ok\">AFINADO</b> (in tune) lights up when you hold right on the note.",
    "tuner.li4": "It doesn't correct your voice: it shows you, so you learn to do it yourself.",

    "track.title": "Your tracks, your way",
    "track.text": "Load the song you're learning (MP3, WAV, FLAC, M4A, OGG) and sing along.",
    "track.li1": "<b>Pitch:</b> move it up or down up to 6 semitones to fit your range, without changing the tempo.",
    "track.li2": "<b>Speed:</b> 50% to 150% without changing the pitch, to nail that tricky passage step by step.",
    "track.li3": "<b>A–B loop:</b> mark the part that gives you trouble and repeat it as many times as you like.",

    "rec.title": "Record and listen back",
    "rec.text": "Hearing yourself recorded is the fastest way to improve. One click records 24-bit WAV: voice with the track, voice only, or both as separate files to mix later. Takes are saved to your <code>Music\\SonoRack</code> folder.",

    "cmp.eyebrow": "No hassle",
    "cmp.title": "What takes half an hour in a DAW is a double-click here",
    "cmp.daw.t": "With a DAW",
    "cmp.daw1": "Install the program",
    "cmp.daw2": "Set up the audio driver (ASIO)",
    "cmp.daw3": "Find reverb, delay, compressor plugins…",
    "cmp.daw4": "Install and activate them",
    "cmp.daw5": "Create a track and arm it for recording",
    "cmp.daw6": "Turn on monitoring and build the effects chain",
    "cmp.daw7": "Add another app to check pitch and another to change the track's key",
    "cmp.sr.t": "With SonoRack",
    "cmp.sr1": "Open SonoRack.exe",
    "cmp.sr2": "Sing",
    "cmp.sr": "Effects, tuner, tracks and recorder are already there, with ready-to-use presets.",

    "fx.eyebrow": "Studio sound, zero lag",
    "fx.title": "Sing with real-time effects",
    "fx.lead": "Plug in your mic, put on headphones and hear yourself like in a studio or on stage. SonoRack processes your voice with just <b>11 ms</b> of delay, with no ASIO or special hardware: no echo to throw you off. Perfect for rehearsing at home, preparing for a show, or just enjoying singing.",
    "fx.gate": "Silences background noise when you're not singing.",
    "fx.eq.name": "Equalizer",
    "fx.eq": "Lows, mids and highs, with a low-cut filter.",
    "fx.comp.name": "Compressor",
    "fx.comp": "Evens out the soft and loud parts.",
    "fx.deess": "Tames harsh “s” and “sh” sounds.",
    "fx.sat.name": "Saturation",
    "fx.sat": "Tube warmth, with a single knob.",
    "fx.dbl": "A wide, doubled voice, from double-tracking to chorus.",
    "fx.delay": "Echoes with tap tempo and stereo ping-pong.",
    "fx.verb": "From a small room to a cathedral.",
    "fx.pill1": "Ready-made presets: Natural, Ballad, Bright Pop, Rock, Radio, Space Echo…",
    "fx.pill2": "Save your own and export them to share",
    "fx.pill3": "Collapsible units and adjustable interface size",

    "start.eyebrow": "In two minutes",
    "start.title": "Get started",
    "start.s1.t": "Download it",
    "start.s1": "It's a single file: nothing to install. Save it anywhere and double-click to open.",
    "start.s2.t": "Plug in mic and headphones",
    "start.s2": "Use <b>headphones</b>: with speakers the mic picks up its own sound and feeds back.",
    "start.s3.t": "Turn on MONITOR and sing",
    "start.s3": "Adjust the gain until the meter reaches yellow when you sing loud. That's it!",

    "req.os.t": "System",
    "req.os": "Windows 10 or 11 (64-bit)",
    "req.mic.t": "Microphone",
    "req.mic": "USB, headset, or through an audio interface",
    "req.hp.t": "Headphones",
    "req.hp": "Wired: Bluetooth adds latency",
    "req.inst.t": "Install",
    "req.inst": "None: a portable .exe, no drivers or ASIO",

    "faq.eyebrow": "FAQ",
    "faq.title": "Common questions",
    "faq.q1": "Is it really free?",
    "faq.a1": "Yes, fully: no paid tiers, no ads, no accounts. If it helps you and you'd like to support the project, you can buy me a cafecito (a coffee).",
    "faq.q2": "Windows says “Windows protected your PC”. Is it safe?",
    "faq.a2": "That warning shows up for new programs that don't have a paid code-signing certificate yet. Click <b>More info</b>, then <b>Run anyway</b>. The source code is on GitHub for anyone to review.",
    "faq.q3": "Does it correct pitch, like autotune?",
    "faq.a3": "No, on purpose. SonoRack is for practice: the tuner shows you how you're singing so you learn to fix it yourself, without masking your voice.",
    "faq.q4": "Can I use other apps while I sing?",
    "faq.a4": "To reach 11 ms latency, SonoRack uses your mic and headphones in exclusive mode while MONITOR is on. If another app needs them (Discord, your browser…), turn MONITOR off and they're freed instantly.",
    "faq.q5": "Where are my recordings and presets saved?",
    "faq.a5": "Recordings go to <code>Music\\SonoRack</code>. Your presets and settings live in <code>%APPDATA%\\SonoRack</code>, and you can export them to a file to back them up or share them.",
    "faq.q6": "Does it work on Mac or Linux?",
    "faq.a6": "For now, Windows 10 and 11 only.",

    "cafe.title": "SonoRack is free and will stay that way",
    "cafe.text": "If it helps you sing better, you can buy me a cafecito (an Argentine “buy me a coffee”). Every contribution helps add improvements and keep the project alive. Thank you!",
    "cafe.button": "☕ Buy me a Cafecito",

    "final.title": "Ready to practice?",
    "final.download": "Download SonoRack",
    "final.os": "Windows 10 &amp; 11",
    "final.releases": "Previous versions and release notes",
    "footer.made": "Made with ♥ for singers",

    "alt.app": "The SonoRack window: tuner, equalizer, compressor and delay in a studio-rack style",
    "alt.tuner": "SonoRack tuner showing the note B3 and the pitch line with vibrato",
    "alt.practice": "Track player with pitch, speed and A–B loop, and the recorder",
    "alt.effects": "De-esser, saturation, doubler and delay units in SonoRack",
  };

  const KEY = "sonorack-lang";
  const meta = (sel) => document.querySelector(sel);
  const textEls = [...document.querySelectorAll("[data-i18n]")];
  const altEls = [...document.querySelectorAll("[data-i18n-alt]")];

  // El español es lo que ya está en la página: lo guardamos para poder volver.
  const ES = {
    "meta.title": document.title,
    "meta.description": meta('meta[name="description"]').content,
  };
  textEls.forEach(el => ES[el.dataset.i18n] = el.innerHTML);
  altEls.forEach(el => ES[el.dataset.i18nAlt] = el.alt);
  const DICT = { es: ES, en: EN };

  function apply(lang) {
    const d = DICT[lang] || ES;
    const t = (k) => d[k] ?? ES[k];
    document.documentElement.lang = lang;
    document.title = t("meta.title");
    meta('meta[name="description"]').content = t("meta.description");
    meta('meta[property="og:title"]').content = t("meta.title");
    textEls.forEach(el => el.innerHTML = t(el.dataset.i18n));
    altEls.forEach(el => el.alt = t(el.dataset.i18nAlt));
    document.querySelectorAll("[data-lang]").forEach(b => {
      const on = b.dataset.lang === lang;
      b.classList.toggle("active", on);
      b.setAttribute("aria-pressed", on);
    });
  }

  function initial() {
    const q = new URLSearchParams(location.search).get("lang");
    if (q === "es" || q === "en") return q;
    try { const s = localStorage.getItem(KEY); if (s === "es" || s === "en") return s; } catch (e) {}
    return (navigator.language || "es").toLowerCase().startsWith("es") ? "es" : "en";
  }

  document.querySelectorAll("[data-lang]").forEach(b => b.addEventListener("click", () => {
    const lang = b.dataset.lang;
    try { localStorage.setItem(KEY, lang); } catch (e) {}
    apply(lang);
  }));

  apply(initial());
})();
