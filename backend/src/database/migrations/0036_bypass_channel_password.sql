-- Administrators and the Owner may join password-protected channels without entering the password.
INSERT OR IGNORE INTO `permissions` (`name`) VALUES ('bypassChannelPassword');
--> statement-breakpoint
-- Selecting from `roles` leaves a fresh database, whose roles are seeded after migrating, untouched.
INSERT OR IGNORE INTO `role_permissions` (`role`, `permission`)
SELECT `id`, 'bypassChannelPassword' FROM `roles`
WHERE `id` IN ('00000000-0000-4000-8000-000000000103', '00000000-0000-4000-8000-000000000104');
