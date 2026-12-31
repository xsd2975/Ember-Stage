// Inside Piano. The processor owns the eight automatic Live memories, so
// they outlive the editor. A snapshot contains one Program only. Host state
// adds the inactive slots and the pre-Live Program as flat siblings.
struct ProgramSnapshot {
    MemoryBlock data;
    String path, name;
};
std::atomic<int> liveSlot{-1}, bankHint{-1};

private:
struct LiveMemory {
    std::array<ProgramSnapshot, 8> slots;
    ProgramSnapshot previous;
};
LiveMemory live;
int requestedLive = -1, requestedBank = -1;

void writeProgramLocked(XmlElement &xml) {
    bool loading = programRequest.isNotEmpty();
    if (loading)
        xml.setAttribute("loading", true);
    xml.setAttribute("preset", loading && restoreTitle.isNotEmpty() ? restoreTitle : presetTitle);
    if (artist || loading) {
        auto path = programRequest.isNotEmpty() ? programRequest : programPath;
        xml.setAttribute("artist", File(path).getRelativePathFrom(artistFolder()));
        if (programRequest.isEmpty() || restoreProgram) {
            auto current = programRequest.isEmpty() ? capture(panel) : restorePanel;
            auto saved = desired;
            if (!loading) {
                if (!current.rotary)
                    saved.set(515, 1, bypassFast.load());
                if (int bpm = pedalBpm.load())
                    saved.set(67, 8, bpm - 30);
            }
            saved.save(xml, libraryPaths());
            xml.setAttribute("artistPanel", String::toHexString(&current, sizeof(current), 0));
        }
    }
    xml.setAttribute("presetIndex", loading ? requestedCombo : presetIndex.load());
    xml.setAttribute("scene", scene.load());
    xml.setAttribute("first", layers[0].load());
    xml.setAttribute("second", layers[1].load());
    for (int i = 0; i < 6; i++)
        xml.setAttribute(ids[i], knobs[i]->get());
}
ProgramSnapshot snapshotLocked() {
    ProgramSnapshot s;
    XmlElement xml("Ember");
    writeProgramLocked(xml);
    s.name = xml.getStringAttribute("preset");
    s.path = programRequest.isNotEmpty() ? programRequest : programPath;
    copyXmlToBinary(xml, s.data);
    return s;
}
// Called before replacing desired. A rapid second request must not capture
// an unfinished load as the edits of the still-sounding first Program.
void prepareLiveLocked(bool hardReset, int target) {
    requestedLive = isPositiveAndBelow(target, 8) ? target : -1;
    if (hardReset || !artist || programRequest.isNotEmpty())
        return;
    if (int active = liveSlot.load(); active >= 0)
        live.slots[active] = snapshotLocked();
    else if (requestedLive >= 0)
        live.previous = snapshotLocked();
}

static void writeLive(XmlElement &root, const LiveMemory &memory, int active) {
    XmlElement *group = nullptr;
    auto save = [&](const ProgramSnapshot &s, int slot) {
        if (!s.data.getSize())
            return;
        if (auto xml = getXmlFromBinary(s.data.getData(), (int)s.data.getSize())) {
            if (group == nullptr) {
                group = root.createNewChildElement("Live");
                group->setAttribute("active", active);
            }
            xml->setAttribute("slot", slot);
            group->addChildElement(xml.release());
        }
    };
    for (int i = 0; i < 8; ++i)
        if (i != active)
            save(memory.slots[i], i);
    // The selected slot already lives in the top-level Program.
    if (active >= 0)
        save(memory.previous, -1);
}

int readLive(const XmlElement &root, LiveMemory &memory) {
    auto *group = root.getChildByName("Live");
    if (!group)
        return -1;
    for (auto *child = group->getFirstChildElement(); child; child = child->getNextElement()) {
        int slot = child->getIntAttribute("slot", -2);
        if (slot < -1 || slot >= 8 || !child->hasTagName("Ember") || child->getNumChildElements() ||
            !child->hasAttribute("artist") || !child->hasAttribute("artistPanel"))
            continue;
        auto &s = slot < 0 ? memory.previous : memory.slots[slot];
        auto path = artistFolder().getChildFile(child->getStringAttribute("artist"));
        s.path = path.getFullPathName();
        s.name = child->getStringAttribute("preset");
        XmlElement program(*child);
        program.removeAttribute("slot");
        copyXmlToBinary(program, s.data);
    }
    int active = group->getIntAttribute("active", -1);
    return isPositiveAndBelow(active, 8) && memory.previous.data.getSize() ? active : -1;
}

static bool readPanel(const XmlElement &xml, ProgramPanel &saved) {
    MemoryBlock data;
    data.loadFromHexString(xml.getStringAttribute("artistPanel"));
    if (data.getSize() != sizeof(saved))
        return false;
    std::memcpy(&saved, data.getData(), sizeof(saved));
    bool valid = saved.scene <= 1 && saved.rotary <= 2 && saved.drive <= 127;
    for (auto v : saved.levels)
        valid &= v <= 127;
    for (auto v : saved.bars)
        valid &= v <= 8;
    return valid;
}
Result applyProgram(const XmlElement &xml, bool host, int slot, int bank = -1, int part = -1, String source = {}) {
    if (xml.hasAttribute("artist")) {
        EditState edit;
        if (!edit.restore(xml, libraryPaths()))
            return Result::fail("Missing sample or invalid Program edits");
        ProgramPanel saved{};
        bool valid = readPanel(xml, saved);
        if (!valid && slot >= 0)
            return Result::fail("Invalid Live Program");
        auto result = openArtist(artistFolder().getChildFile(xml.getStringAttribute("artist")),
                                 valid ? &saved : nullptr, edit,
                                 valid ? xml.getStringAttribute("preset") : String(),
                                 valid ? xml.getIntAttribute("presetIndex", -1) : -1, host, slot, bank, part, source);
        if (result.failed())
            return result;
    } else {
        restoreLegacy(xml, host, source);
    }
    // Queue first so the outgoing Live slot saves its own knob values.
    for (int i = 0; i < 6; i++)
        *knobs[i] = jlimit(0.f, 1.f, (float)xml.getDoubleAttribute(ids[i], defaults[i]));
    return Result::ok();
}

public:
void stopPreview() {
    std::lock_guard l(mutex);
    cancelPreviewLocked();
}
void previewProgram(const ProgramSnapshot &s) {
    PreviewRequest request;
    request.path = s.path;
    bool valid = s.path.isNotEmpty();
    if (valid && !s.data.isEmpty()) {
        auto xml = getXmlFromBinary(s.data.getData(), (int)s.data.getSize());
        valid = xml && readPanel(*xml, request.panel) && request.edit.restore(*xml, libraryPaths());
        if (valid) {
            request.saved = true;
            for (int i = 0; i < 6; ++i)
                request.params[i] = jlimit(0.f, 1.f, (float)xml->getDoubleAttribute(ids[i], defaults[i]));
        }
    } else {
        for (int i = 0; i < 6; ++i)
            request.params[i] = knobs[i]->get();
    }
    std::lock_guard l(mutex);
    cancelPreviewLocked();
    if (s.path.isEmpty() || !artist || programRequest.isNotEmpty())
        return;
    if (!valid) {
        previewState = Preview::failed;
        return;
    }
    previewRequest = std::move(request);
    queuedPreview = true;
    previewState = Preview::loading;
    ready.notify_one();
}
void previewLive(int slot) {
    ProgramSnapshot s;
    {
        std::lock_guard l(mutex);
        if (isPositiveAndBelow(slot, 8) && slot != liveSlot)
            s = live.slots[slot];
    }
    previewProgram(s);
}
ProgramSnapshot captureProgram() {
    std::lock_guard l(mutex);
    return snapshotLocked();
}
Result recallProgram(const ProgramSnapshot &s, int slot = -1, int bank = -1, int part = -1) {
    auto xml = getXmlFromBinary(s.data.getData(), (int)s.data.getSize());
    if (!xml || !xml->hasTagName("Ember") || !xml->hasAttribute("artist"))
        return Result::fail("Invalid Program");
    xml->setAttribute("preset", s.name);
    return applyProgram(*xml, false, slot, bank, part);
}
String liveName(int slot) {
    if (!isPositiveAndBelow(slot, 8))
        return {};
    std::lock_guard l(mutex);
    return liveSlot == slot ? presetTitle : live.slots[slot].name;
}
Result selectLive(int slot) {
    if (slot < -1 || slot >= 8)
        return Result::fail("Invalid Live slot");
    ProgramSnapshot target;
    {
        std::lock_guard l(mutex);
        if (!artist || programRequest.isNotEmpty())
            return Result::fail("Wait for the Program to finish loading.");
        if (slot == liveSlot)
            return Result::ok();
        target = slot < 0 ? live.previous : live.slots[slot];
        if (slot >= 0 && !target.data.getSize()) {
            // Seed an unused slot with the current sound, without retriggering.
            prepareLiveLocked(false, slot);
            liveSlot = slot;
            return Result::ok();
        }
    }
    return recallProgram(target, slot, slot < 0 ? bankHint.load() : -1);
}
void renameStoredProgram(String title, int bank) {
    std::lock_guard l(mutex);
    if (programRequest.isEmpty()) {
        prepareLiveLocked(false, -1);
        bankHint = bank;
        liveSlot = -1;
        userSource.clear();
        presetTitle = title;
        presetIndex = -1;
    }
}
void getStateInformation(MemoryBlock &b) override {
    XmlElement xml("Ember");
    LiveMemory memory;
    int active;
    {
        std::lock_guard l(mutex);
        writeProgramLocked(xml);
        active = programRequest.isNotEmpty() ? requestedLive : liveSlot.load();
        memory = live;
        const auto &source = programRequest.isNotEmpty() ? requestedSource : userSource;
        if (source.isNotEmpty())
            xml.setAttribute("userPreset", source);
        if (const int bank = programRequest.isNotEmpty() ? requestedBank : bankHint.load(); bank >= 0)
            xml.setAttribute("bankSlot", bank);
    }
    writeLive(xml, memory, active);
    xml.setAttribute("octaveLabels", octaveLabels.load());
    xml.setAttribute("globalTranspose", globalTranspose.load());
    xml.setAttribute("fineTune", fineTune.load());
    xml.setAttribute("dimLeds", dimLeds.load());
    xml.setAttribute("view", view.load());
    xml.setAttribute("scroll", scroll.load());
    saveSound(xml);
    saveMidi(xml);
    saveControllers(*xml.createNewChildElement("EmberControllers"));
    pedals.save(xml);
    output.save(xml);
    copyXmlToBinary(xml, b);
}
void setStateInformation(const void *ptr, int n) override {
    auto xml = getXmlFromBinary(ptr, n);
    if (!xml || !xml->hasTagName("Ember"))
        return;
    LiveMemory memory;
    int active = readLive(*xml, memory);
    auto origin = xml->getStringAttribute("userPreset");
    if (!File::isAbsolutePath(origin) || !origin.endsWithIgnoreCase(".emberpreset"))
        origin.clear();
    auto result = applyProgram(*xml, true, active, xml->getIntAttribute("bankSlot", -1), -1, origin);
    if (result.failed()) {
        std::lock_guard l(mutex);
        programStatus = "Artist Program missing";
        return;
    }
    {
        std::lock_guard l(mutex);
        live = std::move(memory);
    }
    restoreMidi(*xml);
    restoreControllers(xml->getChildByName("EmberControllers"));
    pedals.restore(*xml);
    output.restore(*xml);
    globalTranspose = jlimit(-6, 6, xml->getIntAttribute("globalTranspose"));
    fineTune = jlimit(-50, 50, xml->getIntAttribute("fineTune"));
    dimLeds = xml->getBoolAttribute("dimLeds");
    scroll = jlimit(0, 10000, xml->getIntAttribute("scroll"));
    const int page = xml->getIntAttribute("view");
    view = page == 1 || page == settingsView || page == studioView ? page : 0;
    octaveLabels = xml->getBoolAttribute("octaveLabels");
    for (int i = 0; i < soundCount; ++i)
        sound[i] = clampSound(i, xml->getIntAttribute("acoustic" + String(i),
                                                     i == pedalLevel ? pedalReferenceDb : 0));
}
