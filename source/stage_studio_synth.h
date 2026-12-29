// Keep the inverted LCD legend local to the sound selector. The modulation
// and envelope graphs use the same baselines as the controls below them.
constexpr uint32 ink = 0xff0b1214;
auto field = [&](SBox b, int id, String title, uint32 tint = stMint) {
    bool hot = hit(b, SK::dial, id) || studioHot(SK::envNode, id);
    if (!canvas)
        return;
    bool morph = editEndpoint(id);
    if (morph) {
        studioHalo(*canvas, b);
        tint = stBlue;
    }
    if (morph || hot)
        rect(b, morph ? 0xff123c55 : 0xff263638, 2);
    int v = menuValue(id);
    auto bar = b.reduced(5, 0).withTop(b.getBottom() - 4).withHeight(2);
    auto scale = [&](int n) { return arpRange(id) ? jmin(12, n / 8) / 12.f : n / 127.f; };
    float unit = scale(v);
    float start = (id == 273 || id == 274 || id == 182) ? .5f : 0.f;
    rect(bar, 0xff3d4949);
    if (morph)
        start = scale(p.targetValue(*Piano::destination(id), uiFocus(), edit));
    rect({bar.getX() + jmin(start, unit) * bar.getWidth(), bar.getY(),
          std::abs(unit - start) * bar.getWidth(), 2},
         tint);
    rect({bar.getX() + unit * bar.getWidth() - 1, bar.getY() - 1, 2, 4}, tint);
    text(b.reduced(3, 0).withTrimmedBottom(4), hot ? studioReadout(id, v) : title, 14, hot || morph ? tint : stText);
};
auto screenKey = [&](SBox b, String label, SK kind, int id, bool active = false) {
    bool hot = hit(b, kind, id);
    if (hot)
        rect(b, 0xff243536, 2);
    if (active)
        rect(b.reduced(6, 0).withTop(b.getBottom() - 2), stMint);
    text(b.reduced(3, 0), label, 14, active ? stMint : hot ? stText : stSub, Justification::centred, active);
};
auto display = row(first, 53, 92);
rect(display.expanded(3), 0xff364647, 3);
rect(display.expanded(2), stGlass, 2);
auto header = display.withHeight(19);
const String suffix = "   " + String::charToString('A' + synLayer);
if (synP(80)) {
    rect(header, stLCD);
    text(header, "EXTERN" + suffix, 14, ink);
    int ch = p.externChannels[synLayer].load();
    screenKey(row(first, 84, 44),
              studioHot(SK::action, extSettings) ? (ch ? "MIDI Ch " + String(ch) : String("Channel off"))
                                                 : String("Controller routing"),
              SK::action, extSettings, true);
    for (int i = 0; i < 3; ++i)
        field(stCell(row(first, 198, 38), i, 3), 280 + i, choiceOf(i, {"CC 1", "CC 2", "Program"}));
} else {
    auto uni = header.removeFromRight(77);
    rect(header, stLCD);
    if (!synP(0)) {
        auto info = header.removeFromRight(58);
        bool hot = hit(info, SK::page, stLayerEdit);
        text(info, "INFO", 13, hot ? stText : ink, Justification::centred, true);
    }
    text(header, (synP(0) ? "OSC WAVEFORM" : "SAMPLE") + suffix, 14, ink);
    bool uniHot = hit(uni.expanded(0, 2), SK::cycle, 188);
    int unison = synP(298, 2);
    text(uni, uniHot ? String(unison) : String("Unison"), 14, unison || uniHot ? stMint : stSub);
    if (unison)
        rect(uni.reduced(9, 0).withTop(71), stMint);
    String control = "Osc ctrl";
    if (synP(0)) {
        const int type = synV(2, 2), cat = synV(7, 3), item = synV(11, 6);
        const auto category = synCategory(type, cat);
        const String group = category.name, name = synWave(item);
        const bool fm = type == 1 || type == 2;
        control = fm ? "Mod" : group == "MULTI" || group == "SUPER" ? "Detune"
                  : group == "SUB OSC" ? "Mix" : group == "SYNC" ? "Sync" : "Osc ctrl";
        auto waveBox = row(first, 75, 34);
        if (hit(waveBox, SK::action, oscWave))
            rect(waveBox, 0xff213541);
        text(waveBox.withTrimmedRight(78).withTrimmedLeft(4), name, 25, stLCD, left);
        if (canvas && canvas->clipRegionIntersects(waveBox.toNearestInt()))
            studioOscillator(*canvas, type, group, item, name);
        for (int i = 0; i < 3; ++i) {
            auto cell = stCell(row(first, 109, 36), i, 3, 4);
            bool hot = hit(cell, SK::action, oscType + i);
            String value = i == 0 ? String(synTypeNames[type]) : i == 1 ? group :
                           String(item + 1) + " (" + String(category.count) + ")";
            rect(cell, hot ? 0xff28443f : 0xff172326, 2);
            auto key = cell.removeFromTop(15);
            text(key.withTrimmedLeft(7), i == 0 ? "TYPE" : i == 1 ? (fm ? "ALGO" : "CAT") :
                 type == 1 ? "PARTIAL" : type == 2 ? "PITCH" : "WAVE", 11.5f, stMint, left);
            text(cell.reduced(7, 0).withTrimmedRight(10), value, 15, stText, left);
            caret(cell.getRight() - 10, cell.getCentreY(), stMint);
        }
    } else {
        auto sample = row(first, 76, 34);
        if (hit(sample, SK::action, source))
            rect(sample, 0xff203442);
        text(sample.reduced(5, 0).withTrimmedRight(16), soundName(layer), 21, stLCD, left);
        caret(sample.getRight() - 10, sample.getCentreY(), stMint);
        screenKey(stCell(row(first, 112, 28), 0, 2, 4), "Bright", SK::toggle, 287, synV(346));
        screenKey(stCell(row(first, 112, 28), 1, 2, 4),
                  choiceOf(synV(117, 2), {"Natural", "No dynamics", "Fast + no dyn", "Fast attack"}),
                  SK::cycle, 289);
    }
    constexpr int oscIds[] = {273, 274, 181, 182};
    for (int i = 0; i < 4; ++i)
        field(stCell(row(first, 146, 32), i, 4, 4), oscIds[i],
              i == 2 ? control : choiceOf(i, {"Pitch", "Fine", "", "Env amt"}));
    for (int i = 0; i < 3; ++i)
        screenKey(stCell(row(first, 184, 24), i, 3, 4), choiceOf(i, {"Poly", "Mono", "Legato"}), SK::voice, i,
                  synP(69, 2) == i);
    auto priority = row(first, 212, 28).withWidth(176);
    if (hit(priority, SK::cycle, 290))
        rect(priority, 0xff253133, 2);
    text(priority.withTrimmedLeft(7), "Note priority", 14, stSub, left);
    text(priority.withTrimmedRight(18), choiceOf(synP(71, 2), {"Last", "Low", "High"}), 14,
         synP(69, 2) ? stMint : stSub, right);
    caret(priority.getRight() - 7, priority.getCentreY(), stSub);
    field(row(first, 212, 28).removeFromRight(116), 192, "Glide", synP(69, 2) ? stMint : stSub);
}
for (int i = 0; i < 4; ++i)
    button(stCell(row(midMod, 44, 36), i, 4, 1), choiceOf(i, {"Filter", "LFO", "Arp", "Vibrato"}),
           SK::synthTab, i, studioSynth == i, stMint);
for (int i = 0; i < 3; ++i)
    button(stCell(row(lastMod, 44, 36), i, 3, 1), choiceOf(i, {"Osc env", "Filter env", "Amp env"}),
           SK::envTab, i, studioEnv == i, stLCD);
const auto controlRow = row(mid, 88, 28);
auto synField = [&](int i) { return stCell(row(mid, 194, 28), i, 3, 6); };
if (studioSynth < 3) {
    int group = studioSynth == 0 ? 2852 : studioSynth == 1 ? 2854 : 2853;
    auto options = row(mid, 224, 25);
    button(stCell(options, 0, 3), "Group", SK::action, stFilterGroup + studioSynth, editRead(group, 1), stMint);
    if (studioSynth == 2) {
        button(stCell(options, 1, 3), "KB sync", SK::action, stKbSync, synP(131), stMint);
        button(stCell(options, 2, 3), "Pattern", SK::page, stArpEdit, stPage == stArpEdit || synP(130), stMint);
    } else {
        button(stCell(options, 1, 3), "KB hold", SK::toggle, 166, editRead(2855, 1), stMint);
        button(stCell(options, 2, 3), "Exclude", SK::action, stExclude, !synP(126), stMint);
    }
}
if (studioSynth == 0) {
    power(controlRow.withWidth(32), 187, stMint);
    auto filterKey = [&](int i) { return stCell(controlRow.withTrimmedLeft(36), i, 3, 4); };
    screenKey(filterKey(0), synFilterNames[jmin(5, synV(210, 3))], SK::cycle, 269);
    screenKey(filterKey(1), studioHot(SK::cycle, 270) ? synTrackName() : String("KBD TRK"),
              SK::cycle, 270, synV(275, 2));
    screenKey(filterKey(2),
              studioHot(SK::cycle, 271) ? String(synV(277, 2)) : String("Drive"), SK::cycle, 271,
              synV(277, 2));
    field(synField(0), 183, "Cutoff");
    field(synField(1), 184, synV(210, 3) == 3 ? "HP freq" : "Resonance");
    field(synField(2), 185, "Env amt");
} else if (studioSynth == 3) {
    const int mode = synP(64, 3);
    for (int i = 0; i < 6; ++i)
        screenKey(stCell(controlRow, i, 6, 3), choiceOf(i, {"Off", "On", "Dly", "Whl", "A.T.", "Ped"}),
                  SK::vibrato, i, mode == i);
    field(synField(0), 275, "Rate");
    field(synField(1), 276, "Amount", mode == 3 ? stSub : stMint);
    screenKey(synField(2), studioHot(SK::cycle, 277) ? synVibReadout(277) : String("Delay"),
              SK::cycle, 277, mode == 2);
} else {
    bool lfo = studioSynth == 1;
    if (lfo) {
        screenKey(stCell(controlRow, 0, 2), synLfoNames[jmin(4, synV(121, 3))], SK::cycle, 272);
        screenKey(stCell(controlRow, 1, 2), synTargets[synV(119, 2)], SK::cycle, 186);
    } else {
        power(controlRow.withWidth(32), 167, stMint);
        screenKey(stCell(controlRow.withTrimmedLeft(36), 0, 2), synArpModes[jmin(2, synP(128, 2))], SK::cycle,
                  193);
        screenKey(stCell(controlRow.withTrimmedLeft(36), 1, 2),
                  choiceOf(synP(163, 2), {"Up", "Down", "Up / down", "Random"}), SK::cycle, 278);
    }
    field(synField(0), lfo ? 180 : 191, "Rate");
    field(synField(1), lfo ? 179 : 194, lfo ? "Amount" : synP(128, 2) == 2 ? "Gate" : "Range");
    screenKey(synField(2), "Sync", SK::action, lfo ? lfoSync : arpSync, lfo ? synV(124) : synP(166));
}
auto grid = [&](SBox b) {
    rect(b, ink, 2);
    for (int k = 1; k < 12; ++k)
        rect({b.getX() + k * b.getWidth() / 12, b.getY(), 1, b.getHeight()}, 0xff1b2728);
    for (int k = 1; k < 4; ++k)
        rect({b.getX(), b.getY() + k * b.getHeight() / 4, b.getWidth(), 1}, 0xff1b2728);
};
auto drawTrace = [&](Path curve, uint32 col, SBox box) {
    canvas->setColour(Colour(col));
    canvas->strokePath(curve, PathStrokeType(1.8f));
    curve.lineTo(curve.getCurrentPosition().x, box.getBottom());
    curve.lineTo(box.getX() + 6, box.getBottom());
    curve.closeSubPath();
    canvas->setGradientFill(ColourGradient(Colour(col).withAlpha(.31f), 0, box.getY(),
                                           Colour(col).withAlpha(.02f), 0, box.getBottom(), false));
    canvas->fillPath(curve);
};
if (canvas && canvas->clipRegionIntersects({548, 120, 296, 74})) {
    auto plot = row(mid, 122, 70);
    grid(plot);
    if (studioSynth == 2) {
        int count = synLength();
        for (int i = 0; i < count; ++i) {
            auto b = stCell(plot.reduced(6, 7), i, count, 3);
            int gate = synP(130) ? synP(synCell(2, i), 2) : 0;
            bool lit = menuValue(167) && stArpStep == i;
            rect(b, lit ? 0xff244a55 : 0xff192731, 2);
            int direction = synP(163, 2);
            int step = direction == 1   ? 7 - i % 8
                       : direction == 2 ? 2 * std::abs(4 - i % 8)
                       : direction == 3 ? (i * 5 + 3) % 8
                                        : i % 8;
            if (synP(130) && synP(synCell(3, i), 2) == 1)
                dot(b.getCentreX(), b.getY() + 3, 2, stGold);
            if (gate != 3)
                rect(b.withTrimmedTop(39 - 4.f * step).withWidth(b.getWidth() * (gate == 0 ? .68f : 1.f)),
                     lit ? stText : stMint, 2);
            if (lit)
                rect(b.withHeight(2), stText);
        }
    } else if (studioSynth == 3) {
        // One second of modulation. Preview the most recent key's delay and fade.
        const auto motion = p.vibratoMotion[synLayer].load(std::memory_order_relaxed);
        const int mode = synP(64, 3);
        const float phase = mode ? (motion & 65535) / 65535.f : 0.f;
        const float depth = mode == 0 ? synV(340, 6) / 50.f : (motion >> 16) / 65535.f;
        const float hz = 2.f + synVibRateStep() * .1f;
        const float delay = .1f * (synDelay() + 1);
        const float fade = .149994f + delay * (.235313f + delay * (.0788671f - .0265078f * delay));
        Path wave;
        for (int i = 0; i <= 224; ++i) {
            float x = i / 224.f, age = float((stNow - stStrike) * .001) + x - 1;
            float gain = mode == 2 && stGate ? jlimit(0.f, 1.f, (age - delay) / fade) : 1.f;
            float y = 157 - 29 * gain * depth * std::sin(MathConstants<float>::twoPi * (phase + hz * (x - 1)));
            if (i)
                wave.lineTo(554 + 284 * x, y);
            else
                wave.startNewSubPath(554, y);
        }
        drawTrace(wave, mode ? stMint : stSub, plot);
        if (mode) {
            auto end = wave.getCurrentPosition();
            dot(end.x, end.y, 6, 0x4681d6bb);
            dot(end.x, end.y, 3, stText);
        }
    } else {
        Path curve;
        bool lfo = studioSynth == 1;
        int type = lfo ? synV(121, 3) : synV(210, 3);
        float f = .06f + .88f * menuValue(183) / 127.f, res = menuValue(184) / 127.f;
        float amount = menuValue(179) / 127.f;
        if (!lfo && menuValue(187)) {
            float mod =
                synV(119, 2) == 3 && (stGate || stEnergy > 0) ? (.5f + .5f * stLfoValue) * amount : 0.f;
            float tracking = (stNote - 60) * synV(275, 2) / (3.f * 127);
            f = jlimit(.04f, .96f, f + .88f * (studioFilterSweep() + mod + tracking));
        }
        bool sampleHold = lfo && type == 4 && synV(119, 2);
        float point = lfo ? (sampleHold ? (7 + stLfoPhase) / 8 : stLfoPhase) : f;
        float markerY = 0;
        for (int i = 0; i <= 224; ++i) {
            float x = i / 224.f, y;
            if (lfo) {
                constexpr float levels[] = {.6f, -.5f, .3f, .9f, -.7f, .1f, .8f, -.3f};
                float triangle = 1 - 4 * std::abs(std::fmod(x + .25f, 1.f) - .5f);
                float wave = type == 0   ? triangle
                             : type == 1 ? 1 - 2 * x
                             : type == 2 ? 2 * x - 1
                             : type == 3
                                 ? (x < .5f ? 1.f : -1.f)
                                 : (sampleHold ? stHeldLevels[synLayer] : levels)[jmin(7, int(8 * x))];
                y = .5f + (.16f + .30f * amount) * wave;
            } else {
                float t = x - f, slope = type == 0 ? 16.f : 33.f;
                float lp = 1 / (1 + std::exp(t * slope));
                float bump = .32f * res * std::exp(-t * t * 240);
                y = type == 5   ? .62f * (1 - lp) + bump
                    : type == 4 ? (.55f + .4f * res) * std::exp(-t * t * 55)
                    : type == 3 ? .78f * lp / (1 + std::exp((res - x) * 22))
                                : .62f * lp + bump;
            }
            Point<float> pnt(554 + 284 * x, 186 - 58 * y);
            if (i == roundToInt(point * 224))
                markerY = pnt.y;
            if (i)
                curve.lineTo(pnt);
            else
                curve.startNewSubPath(pnt);
        }
        drawTrace(curve, stMint, plot);
        float x = 554 + 284 * point;
        rect({x, 124, 1, 66}, 0x6581d6bb);
        dot(x, markerY, 5 + stEnergy * 7, 0x4681d6bb);
        dot(x, markerY, 3, stText);
    }
}
const int env = 260 + 3 * studioEnv;
int a = menuValue(env), d = menuValue(env + 1), r = menuValue(env + 2);
Point<float> nodes[] = {{891.f + 70 * a / 127.f, 99},
                        {1014, 179.f - 74 * d / 127.f},
                        {1162.f - 80 * r / 127.f, 179.f - 74 * d / 127.f}};
auto envBox = row(last, 88, 104);
if (canvas && canvas->clipRegionIntersects(envBox.toNearestInt())) {
    grid(envBox);
    Path line;
    line.startNewSubPath(886, 186);
    line.lineTo(nodes[0]);
    line.quadraticTo(nodes[0].x + 10, nodes[1].y, nodes[1].x, nodes[1].y);
    line.lineTo(nodes[2]);
    line.quadraticTo(nodes[2].x + 9, 186, 1170, 186);
    drawTrace(line, stLCD, envBox);
    auto segment = [](double ms, double length) { return jlimit(0.f, 1.f, float(ms / length)); };
    double age = stNow - stStrike, attack = synTimeMs(a, 0), release = synTimeMs(r, 2);
    if (stGate || stNow - stRelease < release) {
        Point<float> cursor;
        auto bezier = [](Point<float> from, Point<float> mid, Point<float> to, float t) {
            float u = 1 - t;
            return from * (u * u) + mid * (2 * t * u) + to * (t * t);
        };
        if (!stGate)
            cursor =
                bezier(nodes[2], {nodes[2].x + 9, 186}, {1170, 186}, segment(stNow - stRelease, release));
        else if (age < attack)
            cursor = Point<float>(886, 186) + (nodes[0] - Point<float>(886, 186)) * segment(age, attack);
        else
            cursor = bezier(nodes[0], {nodes[0].x + 10, nodes[1].y}, nodes[1],
                            segment(age - attack, synTimeMs(d, 1)));
        rect({cursor.x, 90, 1, 99}, 0x80cef6ff);
        dot(cursor.x, cursor.y, 7, 0x707aedff);
        dot(cursor.x, cursor.y, 3, stText);
    }
}
for (int i = 0; i < 3; ++i) {
    auto n = nodes[i];
    bool hot = hit({n.x - 9, n.y - 9, 18, 18}, SK::envNode, env + i) || studioHot(SK::dial, env + i);
    dot(n.x, n.y, hot ? 6.f : 4.5f, hot ? stText : stLCD);
    dot(n.x, n.y, 2, ink);
    field(stCell(row(last, 194, 28), i, 3, 6), env + i, choiceOf(i, {"Attack", "Decay", "Release"}), stLCD);
}
auto envOptions = row(last, 224, 25);
if (studioEnv == 0) {
    button(stCell(envOptions, 0, 2), "Env to pitch", SK::toggle, 286, synV(115), stLCD);
    button(stCell(envOptions, 1, 2), "Osc velocity", SK::toggle, 285, synV(116), stLCD);
} else if (studioEnv == 1)
    button(envOptions, "Filter velocity", SK::toggle, 283, synV(331), stLCD);
else
    button(envOptions, "Amp velocity    " + choiceOf(synV(208, 2), {"Off", "I", "II", "III"}), SK::cycle, 284);
