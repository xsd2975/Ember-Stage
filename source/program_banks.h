// Shared by the editor and headless MIDI Program Change on the loader.
static constexpr int bankSize = 64, bankCount = 8, bankCapacity = bankSize * bankCount;
struct BankEntry {
    ProgramSnapshot patch;
    String category, identity;
};
#ifdef EMBER_PANEL_TEST
inline static File testBankFile;
#endif
static File bankFile() {
#ifdef EMBER_PANEL_TEST
    return testBankFile;
#else
    return File::getSpecialLocation(File::userApplicationDataDirectory)
        .getChildFile("Ember Stage").getChildFile("Program Banks.xml");
#endif
}
bool readBanks(std::vector<BankEntry> &bankEntries, bool &memoryProtect, String &bankVersion) const {
    std::vector<BankEntry> entries(bankCapacity);
    const auto file = bankFile();
    memoryProtect = true;
    bankVersion.clear();
    if (!file.existsAsFile()) {
        auto files = artistFolder().findChildFiles(File::findFiles, true, "*.ns4p");
        for (int i = files.size(); --i >= 0;)
            if (files[i].getRelativePathFrom(artistFolder()).startsWithChar('@'))
                files.remove(i);
        files.sort();
        for (int i = 0; i < jmin(bankCapacity, files.size()); ++i) {
            entries[i].patch.path = files[i].getFullPathName();
            entries[i].patch.name = files[i].getFileNameWithoutExtension();
            entries[i].category = "Artist";
        }
    } else {
        if (file.getSize() > 32 * 1024 * 1024)
            return false;
        auto xml = XmlDocument::parse(file);
        if (!xml || !xml->hasTagName("EmberBanks") || xml->getIntAttribute("format") != 1 ||
            xml->getStringAttribute("revision").isEmpty())
            return false;
        auto root = artistFolder();
        for (auto *node : xml->getChildIterator()) {
            int pos = node->getIntAttribute("slot", -1);
            if (!node->hasTagName("Program") || !isPositiveAndBelow(pos, bankCapacity) ||
                entries[pos].patch.name.isNotEmpty())
                return false;
            auto &entry = entries[pos];
            entry.patch.name = node->getStringAttribute("name");
            entry.category = node->getStringAttribute("category");
            auto path = root.getChildFile(node->getStringAttribute("source"));
            if (entry.patch.name.isEmpty() || !path.isAChildOf(root) ||
                (!isInit(path) && !path.hasFileExtension("ns4p")))
                return false;
            entry.patch.path = path.getFullPathName();
            if (auto *state = node->getFirstChildElement()) {
                if (!state->hasTagName("Ember") || node->getNumChildElements() != 1 ||
                    state->getNumChildElements() || !state->hasAttribute("artistPanel") ||
                    !state->hasAttribute("artist") || state->getBoolAttribute("loading") ||
                    root.getChildFile(state->getStringAttribute("artist")) != path)
                    return false;
                AudioProcessor::copyXmlToBinary(*state, entry.patch.data);
                entry.identity = node->getStringAttribute("identity");
                if (entry.identity.isEmpty())
                    entry.identity = String(pos) + "-" + String::toHexString(state->toString().hashCode64());
            }
        }
        memoryProtect = xml->getBoolAttribute("protect", true);
        bankVersion = xml->getStringAttribute("revision");
    }
    bankEntries.swap(entries);
    return true;
}
