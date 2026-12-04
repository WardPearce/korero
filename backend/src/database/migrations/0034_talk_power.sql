ALTER TABLE `channels` ADD `needed_talk_power` integer DEFAULT 0 NOT NULL;--> statement-breakpoint
ALTER TABLE `roles` ADD `talk_power` integer DEFAULT 0 NOT NULL;--> statement-breakpoint
-- Built-in staff roles start with enough talk power to speak over members; every channel starts at 0.
UPDATE `roles` SET `talk_power` = 50 WHERE `id` = '00000000-0000-4000-8000-000000000102';
--> statement-breakpoint
UPDATE `roles` SET `talk_power` = 75 WHERE `id` = '00000000-0000-4000-8000-000000000103';
--> statement-breakpoint
UPDATE `roles` SET `talk_power` = 100 WHERE `id` = '00000000-0000-4000-8000-000000000104';
--> statement-breakpoint
-- Roles that may already server-mute may grant temporary talk power.
INSERT OR IGNORE INTO `permissions` (`name`) VALUES ('grantTalkPower');
--> statement-breakpoint
INSERT OR IGNORE INTO `role_permissions` (`role`, `permission`)
SELECT `role`, 'grantTalkPower' FROM `role_permissions` WHERE `permission` = 'mute';
