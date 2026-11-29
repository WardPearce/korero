ALTER TABLE `hosted_accounts` ADD `recovery_digest` text;
--> statement-breakpoint
ALTER TABLE `hosted_accounts` ADD `wrapped_key` text;
--> statement-breakpoint
CREATE TRIGGER hosted_accounts_recovery_usage_edit AFTER UPDATE OF recovery_digest, wrapped_key ON hosted_accounts BEGIN
  UPDATE hosted_account_usage
  SET bytes = bytes + COALESCE(length(NEW.recovery_digest), 0) + COALESCE(length(NEW.wrapped_key), 0)
    - COALESCE(length(OLD.recovery_digest), 0) - COALESCE(length(OLD.wrapped_key), 0)
  WHERE id = 1;
END;
--> statement-breakpoint
CREATE TRIGGER hosted_accounts_recovery_usage_delete AFTER DELETE ON hosted_accounts BEGIN
  UPDATE hosted_account_usage
  SET bytes = bytes - COALESCE(length(OLD.recovery_digest), 0) - COALESCE(length(OLD.wrapped_key), 0)
  WHERE id = 1;
END;
