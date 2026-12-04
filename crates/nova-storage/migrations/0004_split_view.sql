-- Split view (D-018): set on the left tab of a pair, ratio in per mille; the right tab is the next saved tab.
ALTER TABLE session_tabs ADD COLUMN split_ratio INTEGER;
