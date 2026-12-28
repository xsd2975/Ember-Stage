// Effect order and grouped buses follow the Program rather than the layer list.
static constexpr int enables[] = {218, 219, 220, 228, 229, 230};
static constexpr int selectIds[] = {221, 222, 223, 225, 0, 224};
const int slot = studioFx, effectBit = fxSwitches[slot];
plate = true;
const uint32 tint = finish.scope;
rect({192, 254, 1008, 194}, finish.bus);
rect({192, 254, 1008, 2}, finish.rule);
rect({192, 256, 1008, 42}, finish.strip);
for (int i = 0; i < 6; ++i) {
    auto b = stCell({rackX, 260, rackW, 36}, i, 6, 1);
    bool on = fxRead(fxSwitches[i]);
    bool hot = hit(b, SK::fx, i);
    auto tab = b.withY(256).withHeight(42);
    if (i == slot || hot)
        rect(tab, i == slot ? finish.bus : 0x20ffffff);
    if (i == slot)
        rect(tab.withHeight(3), finish.accent);
    power(b.withWidth(38), enables[i], tint);
    text(b.withTrimmedLeft(40), fxNames[i], 15, slot == i || on ? finish.print : finish.secondary, left, i == slot);
    if (fxGlobal(fxSwitches[i]))
        text(b.withTrimmedLeft(106).withWidth(18), "G", 12, finish.secondary);
    if (canvas) {
        Graphics::ScopedSaveState save(*canvas);
        canvas->addTransform(AffineTransform::translation(b.getRight() - 31.f, 278));
        canvas->setColour(Colour(slot == i ? finish.accent : finish.secondary));
        Path symbol;
        if (i <= 1) {
            for (int rowIndex = 0; rowIndex <= i; ++rowIndex) {
                for (int k = 0; k <= 32; ++k) {
                    float y = (6.f - 2.f * i) * std::sin(MathConstants<float>::twoPi * k / 32) + 6 * rowIndex - 3 * i;
                    if (k)
                        symbol.lineTo(k * .625f, y);
                    else
                        symbol.startNewSubPath(0, y);
                }
            }
        } else if (i == 2) {
            for (int k = 0; k < 3; ++k) {
                float x = 3 + 7.f * k, y = k == 1 ? 3 : -3;
                symbol.startNewSubPath(x, -7);
                symbol.lineTo(x, 7);
                symbol.startNewSubPath(x - 2, y);
                symbol.lineTo(x + 2, y);
            }
        } else if (i == 4) {
            symbol.startNewSubPath(0, 7);
            symbol.lineTo(9, -3);
            symbol.lineTo(20, -7);
        } else {
            int n = i == 3 ? 4 : 8;
            for (int k = 0; k < n; ++k) {
                float x = 19.f * k / (n - 1), h = (8 - 6.f * k / n) * (k % 2 && i == 5 ? .55f : 1.f);
                symbol.startNewSubPath(x, -h);
                symbol.lineTo(x, h);
            }
        }
        canvas->strokePath(symbol, PathStrokeType(1.5f));
    }
}
const int typeBit[] = {64, 131, 405, 359, 231, 397};
const int code = fxRead(typeBit[slot], slot == 4 ? 1 : 4);
String model = slot == 4 ? String(code ? "Fast" : "Normal") : studioModel(selectIds[slot], code);
auto target = stCell(row(first, 312, 108), 0, 2, 12), modelBox = stCell(row(first, 312, 108), 1, 2, 12);
heading(target.withHeight(28), "EFFECTS", stText);
power(target.withHeight(28).removeFromRight(32), 199, tint);
text(row(target, 340, 34), !editRead(347, 1) ? "All FX bypassed" : fxTarget(effectBit), 16,
     fxRead(effectBit) ? finish.accent : finish.secondary, left);
if (slot >= 3)
    button(row(target, 376, 36), "Global", SK::action, globalFx, fxGlobal(effectBit), tint);
else if (fxBus())
    button(row(target, 376, 36), "Group " + String(fxBus() >= 3 ? "synths" : "pianos"), SK::action, groupFx,
           fxBus() >= 3 ? fxSynthGroup : fxPianoGroup, tint);
else
    text(row(target, 376, 36), "Shared organ bus", 14, finish.secondary, left);
rect({529, 316, 1, 108}, finish.rule);
button(row(modelBox, 320, 36), model, slot == 4 ? SK::action : SK::cycle,
       slot == 4 ? int(fastComp) : selectIds[slot], true, tint);
auto aux = row(modelBox, 376, 36);
if (slot == 5)
    choice(aux, "Tone", choiceOf(fxRead(395, 2), {"Normal", "Dark", "Bright"}), 231);
if (slot == 3)
    choice(aux, "Filter", choiceOf(fxRead(326, 2), {"Off", "LP", "HP", "BP"}), 226);
if (slot == 0 && fxCanSync())
    button(aux, "Clock sync", SK::action, delaySync, fxRead(1), tint);
if (slot == 2) {
    for (int i = 0; i < 5; ++i)
        dial(stCell({548, 312, 628, 112}, i, 5), 208 + i,
             code >= 8 ? choiceOf(i, {"Drive", "Cutoff", "Bass", "Reso", "Treble"})
                       : choiceOf(i, {"Drive", "Mid freq", "Bass", "Mid", "Treble"}),
             68);
} else if (slot == 3) {
    for (int i = 0; i < 3; ++i)
        dial(stCell(row(mid, 312, 112), i, 3), 213 + i, choiceOf(i, {"Time", "Feedback", "Mix"}), 68);
    button(stCell(row(last, 320, 36), 0, 2), "Sync", SK::action, delaySync, fxRead(233), tint);
    button(stCell(row(last, 320, 36), 1, 2), "Tap", SK::action, tapDelay,
           fxTapBus == (fxGlobal(232) ? 0 : fxBus()) && Time::getMillisecondCounterHiRes() - fxLastTap < 160,
           tint);
    button(stCell(row(last, 376, 36), 0, 2), "Ping pong", SK::action, pingPong, fxRead(325), tint);
    button(stCell(row(last, 376, 36), 1, 2), "Analog", SK::action, analogDelay, fxRead(324), tint);
} else {
    // Schematic modulation, compression and diffusion shapes.
    const int id = slot < 2 ? 204 + slot * 2 : slot == 4 ? 216 : 217;
    dial(stCell(row(mid, 312, 112), 0, slot < 2 ? 2 : 1), id,
         slot == 0 && code == 9       ? "Position"
         : slot == 0 && code / 2 == 3 ? "Sensitivity"
         : slot < 2                   ? "Rate"
         : slot == 4                  ? "Amount"
                                      : "Dry / wet",
         slot < 2 ? 72 : 86);
    if (slot < 2)
        dial(stCell(row(mid, 312, 112), 1, 2), id + 1, "Amount", 72);
    if (canvas && canvas->clipRegionIntersects({880, 312, 296, 108})) {
        auto b = row(last, 312, 108);
        rect(b, finish.dark ? stGlass : 0xff222628, 2);
        for (int i = 1; i < 12; ++i)
            rect({b.getX() + b.getWidth() * i / 12, b.getY(), 1, 108}, finish.dark ? 0xff192023 : 0xff313639);
        for (int i = 1; i < 4; ++i)
            rect({b.getX(), 312 + 27.f * i, b.getWidth(), 1}, finish.dark ? 0xff192023 : 0xff313639);
        float amount = menuValue(slot < 2 ? id + 1 : id) / 127.f;
        if (slot == 5) {
            // Layered decay contours for the selected space, excited by a key strike.
            for (int k = 0; k < 14; ++k) {
                Path contour;
                float z = k / 13.f;
                for (int i = 0; i <= 120; ++i) {
                    float t = i / 120.f;
                    float time = float(std::fmod(stNow, 4000.) * .004712389);
                    float pulse = float((stNow - stStrike) * .001) - t;
                    float decay = std::exp(-t * (4.6f - .24f * code));
                    float ripples = .78f + .15f * std::sin(33 * t - 3 * z) + .07f * std::sin(66 * t - 8 * z);
                    float wave = stEnergy * (8 * std::sin(32 * t - time) + 10 * std::exp(-70 * pulse * pulse));
                    float h = jlimit(0.f, 59.f, (29 + 28 * amount + wave) * ripples * decay * jmin(1.f, t * 23));
                    float x = 922 - z * 31 + 242 * t, y = 375 + 34 * z - h;
                    if (i)
                        contour.lineTo(x, y);
                    else
                        contour.startNewSubPath(x, y);
                }
                canvas->setColour(Colour(tint).withAlpha(.28f + z * .72f));
                canvas->strokePath(contour, PathStrokeType(1.2f));
            }
        } else {
            const float cycles = 1.f + menuValue(id) / 17.f;
            Path line;
            const float progress = slot == 4 || !studioRateControl(id) ? stEnergy : stFxPhase;
            for (int i = 0; i <= 160; ++i) {
                float t = i / 160.f;
                float y = slot == 4 ? t - amount * .78f * jmax(0.f, t - .38f)
                                    : .5f + .46f * amount * std::sin(t * 6.283185f * cycles);
                Point<float> pt(b.getX() + 9 + t * (b.getWidth() - 18), 408 - 85 * y);
                if (i == roundToInt(progress * 160)) {
                    rect({pt.x, 316, 1, 99}, 0x5585d6fd);
                    dot(pt.x, pt.y, 7, 0x5094dfff);
                    dot(pt.x, pt.y, 3, stText);
                }
                if (i)
                    line.lineTo(pt);
                else
                    line.startNewSubPath(pt);
            }
            canvas->setColour(Colour(tint));
            canvas->strokePath(line, PathStrokeType(2.f));
        }
    }
}
