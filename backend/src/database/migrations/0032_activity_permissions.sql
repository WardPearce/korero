-- Game activities in voice channels. Roles that may already speak in voice may start, join and watch
-- activities; roles that may already mute members may also manage them. Channel overrides are not copied,
-- so a channel denying `speak` still lets members watch a game while listening.
INSERT OR IGNORE INTO `permissions` (`name`) VALUES ('startActivities'), ('joinActivities'), ('spectateActivities'), ('manageActivities');
--> statement-breakpoint
INSERT OR IGNORE INTO `role_permissions` (`role`, `permission`)
SELECT `role`, `capability` FROM `role_permissions`
JOIN (SELECT 'startActivities' AS `capability` UNION ALL SELECT 'joinActivities' UNION ALL SELECT 'spectateActivities')
WHERE `permission` = 'speak';
--> statement-breakpoint
INSERT OR IGNORE INTO `role_permissions` (`role`, `permission`)
SELECT `role`, 'manageActivities' FROM `role_permissions` WHERE `permission` = 'mute';
