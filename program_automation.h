// Inside Piano. Append parameters after the original six without changing their
// IDs or order. MIDI, presets and the panel all read the same atomic values.
enum {
    levelParam = 0,
    morphParam = 7,
    sceneParam = 10,
    barParam = 11,
    driveParam = 20,
    rotaryParam = 21,
    automationCount = 22
};
struct StageParameter final : AudioProcessorParameterWithID {
    std::atomic<int> &target, &pendingValue;
    const int maximum, initial;
    StringArray labels;
    StageParameter(const String &id, const String &title, std::atomic<int> &value, std::atomic<int> &pending,
                   int maxValue, int defaultValue, const String &unit, const StringArray &choices)
        : AudioProcessorParameterWithID(ParameterID(id, 2), title,
                                        AudioProcessorParameterWithIDAttributes().withLabel(unit)),
          target(value), pendingValue(pending), maximum(maxValue), initial(defaultValue), labels(choices) {}
    int decode(float value) const { return roundToInt(jlimit(0.f, 1.f, value) * maximum); }
    float encode(int v) const { return (float)jlimit(0, maximum, v) / maximum; }
    float getValue() const override { return encode(target.load()); }
    float getDefaultValue() const override { return encode(initial); }
    void setValue(float v) override {
        if (!std::isfinite(v))
            return;
        int value = decode(v);
        pendingValue = value;
        target = value;
    }
    int getNumSteps() const override { return maximum + 1; }
    bool isDiscrete() const override { return true; }
    String getText(float v, int length) const override {
        int value = decode(v);
        auto text = labels.isEmpty() ? String(value) : labels[value];
        return length > 0 ? text.substring(0, length) : text;
    }
    float getValueForText(const String &text) const override {
        int index = labels.indexOf(text.trim(), true);
        return encode(index >= 0 ? index : text.getIntValue());
    }
};
StageParameter *automation[automationCount]{};
std::atomic<int> automationWrites[automationCount]{};
void initAutomation() {
    auto bind = [&](int index, String id, String title, std::atomic<int> &value, int maxValue, int initial,
                    String unit = {}, StringArray labels = {}) {
        auto *param =
            new StageParameter(id, title, value, automationWrites[index], maxValue, initial, unit, labels);
        automation[index] = param;
        addParameter(param);
    };
    constexpr const char *ids[] = {"pianoA", "pianoB", "synthA", "organA", "organB", "synthB", "synthC"};
    constexpr const char *parts[] = {"Piano A", "Piano B", "Synth A", "Organ A",
                                     "Organ B", "Synth B", "Synth C"};
    for (int i = 0; i < 7; ++i)
        bind(levelParam + i, String(ids[i]) + "Level", String(parts[i]) + " Level", level(i), 100,
             i == 0 ? 100 : 69, "%");
    bind(morphParam, "morphWheel", "Morph Wheel", morph[0], 127, 0);
    bind(morphParam + 1, "morphAftertouch", "Morph Aftertouch", morph[1], 127, 0);
    bind(morphParam + 2, "morphPedal", "Morph Pedal", morph[2], 127, 0);
    bind(sceneParam, "layerScene", "Layer Scene", scene, 1, 0, {}, {"I", "II"});
    for (int j = 0; j < 9; ++j)
        bind(barParam + j, "organADrawbar" + String(j + 1), "Organ A Drawbar " + String(j + 1), bars[j], 8,
             j < 3 ? 8 : 0);
    bind(driveParam, "rotaryDrive", "Rotary Drive", drive, 127, 20);
    bind(rotaryParam, "rotaryMode", "Rotary Mode", rotary, 2, 0, {}, {"Off", "Slow", "Fast"});
}
// Before queueing a new Program, forget prior host writes. An automation point
// delivered while asynchronous preparation runs must win over the loaded panel.
void snapshotAutomation() {
    for (auto &value : automationWrites)
        value = -1;
}
void replayAutomation() {
    for (auto *parameter : automation) {
        // A concurrent real-time write wins; never spin under the callback lock.
        int panelValue = parameter->target.load();
        int requested = parameter->pendingValue.load();
        if (requested >= 0)
            parameter->target.compare_exchange_strong(panelValue, requested);
    }
}
