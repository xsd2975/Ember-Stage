// Inside main(). Parameter IDs, gestures and state must agree without polling
// the editor or feeding host automation back through MIDI.
{
    MemoryBlock original;
    p.getStateInformation(original);
    auto &parameters = p.getParameters();
    if (parameters.size() != 6 + Piano::automationCount)
        return 241;
    StringArray seen;
    for (int i = 0; i < parameters.size(); ++i) {
        auto *q = dynamic_cast<AudioProcessorParameterWithID *>(parameters[i]);
        if (!q || !q->isAutomatable() || seen.contains(q->paramID) || (i < 6 && q->paramID != ids[i]))
            return 242;
        seen.add(q->paramID);
        if (i >= 6) {
            auto *a = p.automation[i - 6];
            if (a != q || !a->isDiscrete() || a->getNumSteps() != a->maximum + 1)
                return 243;
            for (int v = 0; v <= a->maximum; ++v) {
                auto value = a->encode(v);
                if (std::abs(a->getValueForText(a->getText(value, 128)) - value) > 1.e-6f)
                    return 244;
            }
        }
    }
    auto *level = p.automation[Piano::levelParam];
    struct Monitor final : AudioProcessorParameter::Listener {
        int opened{}, closed{}, moves{};
        void parameterValueChanged(int, float) override { ++moves; }
        void parameterGestureChanged(int, bool begin) override { ++(begin ? opened : closed); }
    } listener;
    level->addListener(&listener);
    auto track = ui.artistTrack(0);
    auto down = mouse(track.getCentreX(), track.getBottom() - track.getHeight() * .23f);
    auto motion = mouse(track.getCentreX(), track.getBottom() - track.getHeight() * .68f);
    editor->mouseDown(down);
    editor->mouseDrag(motion);
    editor->mouseUp(motion);
    level->removeListener(&listener);
    if (listener.opened != 1 || listener.closed != 1 || listener.moves != 2 || p.level(0) != 68)
        return 245;
    // Ensure asynchronous activation never overwrites a host write sent just
    // after setStateInformation(). Hold the callback lock to force the race.
    {
        const ScopedLock audio(p.getCallbackLock());
        p.setStateInformation(original.getData(), (int)original.getSize());
        level->setValue(.37f);
        p.automation[Piano::barParam + 5]->setValue(.75f);
        p.automation[Piano::sceneParam]->setValue(1.f);
        p.automation[Piano::driveParam]->setValue(1.f);
        p.automation[Piano::rotaryParam]->setValue(.5f);
        p.automation[Piano::morphParam]->setValue(1.f);
    }
    if (!waitEdit() || p.level(0) != 37 || p.bars[5] != 6 || p.scene != 1 || p.drive != 127 ||
        p.rotary != 1 || p.morph[0] != 127)
        return 246;
    MemoryBlock edited;
    p.getStateInformation(edited);
    p.setStateInformation(original.getData(), (int)original.getSize());
    if (!waitEdit() || p.level(0) != 100 || p.morph[0] != 0)
        return 247;
    p.setStateInformation(edited.getData(), (int)edited.getSize());
    if (!waitEdit() || p.level(0) != 37 || p.bars[5] != 6 || p.scene != 1 || p.drive != 127 ||
        p.rotary != 1 || p.morph[0] != 0)
        return 248;
    p.setStateInformation(original.getData(), (int)original.getSize());
    if (!waitEdit())
        return 249;
    std::cout << "PASS: 28 host parameters, drag gestures, delayed automation and state" << std::endl;
}
