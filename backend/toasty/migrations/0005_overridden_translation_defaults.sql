ALTER TABLE "translation" ADD COLUMN "overridden_default_pl" TEXT;
ALTER TABLE "translation" ADD COLUMN "overridden_default_en" TEXT;
UPDATE "translation" SET "overridden_default_pl" = CASE WHEN "message_pl" <> "default_pl" THEN "default_pl" END, "overridden_default_en" = CASE WHEN "message_en" <> "default_en" THEN "default_en" END WHERE "customized";
ALTER TABLE "translation" DROP COLUMN "customized";
