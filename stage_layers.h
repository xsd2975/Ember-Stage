// Face delegates bank parsing and patch composition to the processor.
using LayerPatch = Piano::LayerPatch;
static constexpr auto &sectionParts = Piano::sectionParts;
static constexpr auto &sectionTitle = Piano::sectionTitle;
static constexpr auto &partBus = Piano::partBus;
static File layerFile(int section) { return Piano::layerFile(section); }
static bool readLayerBank(int section, std::vector<LayerPatch> &slots, String &stamp) {
    return Piano::readLayerBank(section,slots,stamp);
}
bool writeLayerBank(int section, const std::vector<LayerPatch> &slots, const String &stamp) {
    InterProcessLock lock("EmberStageProgramBanks");
    InterProcessLock::ScopedLockType guard(lock);
    if (!guard.isLocked() || !refreshBanks() || memoryProtect)
        return false;
    if ((int)slots.size() < Piano::partCapacity(section)) return false;
    auto file = layerFile(section);
    if (file.existsAsFile() || stamp.isNotEmpty()) {
        auto old = file.getSize() <= Piano::partFileLimit ? XmlDocument::parse(file) : nullptr;
        if (!old || stamp.isEmpty() || old->getStringAttribute("revision") != stamp)
            return false;
    }
    XmlElement xml("EmberSection");
    xml.setAttribute("format", 1);
    xml.setAttribute("section", section);
    xml.setAttribute("revision", Uuid().toString());
    for (int k = 0; k < Piano::partCapacity(section); ++k) {
        auto &s = slots[k];
        if (!s.mask)
            continue;
        auto *node = xml.createNewChildElement("Preset");
        node->setAttribute("slot", k);
        node->setAttribute("mask", s.mask);
        node->setAttribute("name", s.name);
        node->setAttribute("category", s.category);
        node->setAttribute("body", String::toHexString(s.body.io.delta, 824, 0));
        if (!section)
            node->setAttribute("organ", (int)s.body.organOptions);
        if (section == 2)
            s.body.ext.save(*node);
        for (int i = 0; i < 7; ++i)
            if ((s.mask & (1 << i)) && s.body.paths[i].isNotEmpty())
                node->setAttribute("source" + String(i), p.libraryPaths().store(s.body.paths[i]));
    }
    TemporaryFile tmp(file);
    return xml.writeTo(tmp.getFile()) && tmp.getFile().getSize() <= Piano::partFileLimit &&
           tmp.overwriteTargetFileWithTemporary();
}
// UI sliders show whole percentages. Preserve existing 7-bit values that
// round to the same percentage when borrowing an unrelated section.
ProgramPanel layerPanel() {
    auto live = snapshotPanel();
    auto original = p.artistPanel();
    live.scene = (uint8)p.scene.load();
    for (int i = 0; i < 7; ++i) {
        uint8 raw = original.levels[i];
        live.levels[i] =
            (raw * 100 + 63) / 127 == live.levels[i] ? raw : (uint8)((live.levels[i] * 127 + 50) / 100);
    }
    return live;
}
LayerPatch captureLayer(int section, int single) {
    LayerPatch patch;
    auto &src = patch.body;
    patch.mask =
        single < 0 ? p.layers[p.scene.load()].load() & sectionMask(sectionParts[section][0]) : (1 << single);
    auto panelNow = layerPanel();
    for (int i = 0; i < 7; ++i) {
        if (!(patch.mask & (1 << i)))
            continue;
        if (!panelNow.kinds[i]) {
            patch.mask = 0;
            return patch;
        }
        if (panelNow.kinds[i] == 7 || panelNow.kinds[i] == 8)
            src.paths[i] = pianoFile(i).getFullPathName();
    }
    for (int i = 0; i < 824; ++i)
        src.io.delta[i] = edit.io.base[i] ^ edit.io.delta[i];
    src.ext = edit.ext;
    src.organOptions = edit.organOptions;
    for (int j = 0; j < 9; ++j)
        src.set(68 * 8 + 32 + 19 * j, 4, panelNow.bars[j]);
    for (int i = 0; i < 7; ++i)
        src.set(levelsAt[i], 7, panelNow.levels[i]);
    src.set(472, 1, panelNow.rotary > 0);
    src.set(515, 1, panelNow.rotary ? panelNow.rotary == 2 : p.bypassFast.load());
    src.set(484, 7, panelNow.drive);
    return patch;
}
bool layerCandidate(int section, int target, const LayerPatch &s, EditState &next, ProgramPanel &now) {
    next = edit;
    now = layerPanel();
    return p.mergePart(File(p.artistPath()),section,target,s,next,now);
}
void openLayerLibrary(int section, bool single, bool store) {
    if (!p.programReady() || p.busy())
        return flash("PRESET LIBRARY", "Still loading");
    exitProgramUI();
    int layer = section == 0 ? 3 + orgLayer : section == 1 ? pnoLayer : synUI();
    focusLayer(layer);
    libraryView.openParts(section, single && section ? layer : -1, store);
}
