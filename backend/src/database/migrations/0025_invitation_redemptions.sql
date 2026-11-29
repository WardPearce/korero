CREATE TABLE `invitation_redemptions` (
	`account_id` text PRIMARY KEY NOT NULL,
	`invitation_id` text NOT NULL,
	`redeemed_at` integer NOT NULL,
	FOREIGN KEY (`account_id`) REFERENCES `accounts`(`id`) ON UPDATE no action ON DELETE cascade,
	FOREIGN KEY (`invitation_id`) REFERENCES `invitations`(`id`) ON UPDATE no action ON DELETE no action
);
--> statement-breakpoint
CREATE INDEX `invitation_redemptions_invitation` ON `invitation_redemptions` (`invitation_id`,`redeemed_at`);--> statement-breakpoint
INSERT OR IGNORE INTO `invitation_redemptions` (`account_id`, `invitation_id`, `redeemed_at`)
SELECT `audit`.`target_id`, json_extract(`audit`.`details`, '$.invitationId'), `audit`.`created_at` FROM `audit`
WHERE `audit`.`action` = 'account.registered'
  AND json_extract(`audit`.`details`, '$.invitationId') IN (SELECT `id` FROM `invitations`)
  AND `audit`.`target_id` IN (SELECT `id` FROM `accounts`);
