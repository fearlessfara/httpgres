"""create app_emul_alembic_items

Revision ID: 20261212_0001
Revises:
Create Date: 2026-12-12

"""

from typing import Sequence, Union

from alembic import op

revision: str = "20261212_0001"
down_revision: Union[str, None] = None
branch_labels: Union[str, Sequence[str], None] = None
depends_on: Union[str, Sequence[str], None] = None


def upgrade() -> None:
    op.execute("DROP TABLE IF EXISTS app_emul_alembic_items")
    op.execute(
        """
        CREATE TABLE app_emul_alembic_items (
          id serial PRIMARY KEY,
          name text NOT NULL,
          qty int NOT NULL DEFAULT 0
        )
        """
    )


def downgrade() -> None:
    op.execute("DROP TABLE IF EXISTS app_emul_alembic_items")
