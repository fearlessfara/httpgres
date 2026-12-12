"""SQLAlchemy Core + ORM against live HTTPgres HTTP gateway."""

from __future__ import annotations

from sqlalchemy import ForeignKey, Integer, String, select, text
from sqlalchemy.orm import DeclarativeBase, Mapped, Session, mapped_column, relationship


class Base(DeclarativeBase):
    pass


class Author(Base):
    __tablename__ = "sa_orm_authors"

    id: Mapped[int] = mapped_column(Integer, primary_key=True, autoincrement=True)
    name: Mapped[str] = mapped_column(String(100), nullable=False)
    books: Mapped[list["Book"]] = relationship(back_populates="author")


class Book(Base):
    __tablename__ = "sa_orm_books"

    id: Mapped[int] = mapped_column(Integer, primary_key=True, autoincrement=True)
    title: Mapped[str] = mapped_column(String(200), nullable=False)
    author_id: Mapped[int] = mapped_column(ForeignKey("sa_orm_authors.id"))
    author: Mapped[Author] = relationship(back_populates="books")


def test_core_crud(engine):
    with engine.connect() as conn:
        conn.execute(text("DROP TABLE IF EXISTS sa_orm_books"))
        conn.execute(text("DROP TABLE IF EXISTS sa_orm_authors"))
        conn.execute(
            text(
                """
                CREATE TABLE sa_orm_authors (
                  id SERIAL PRIMARY KEY,
                  name VARCHAR(100) NOT NULL
                )
                """
            )
        )
        conn.execute(
            text(
                """
                CREATE TABLE sa_orm_books (
                  id SERIAL PRIMARY KEY,
                  title VARCHAR(200) NOT NULL,
                  author_id INT NOT NULL REFERENCES sa_orm_authors(id)
                )
                """
            )
        )
        conn.execute(
            text("INSERT INTO sa_orm_authors(name) VALUES (:n)"),
            {"n": "Core Author"},
        )
        row = conn.execute(
            text("SELECT name FROM sa_orm_authors WHERE name = :n"),
            {"n": "Core Author"},
        ).one()
        assert row[0] == "Core Author"
        conn.execute(
            text("UPDATE sa_orm_authors SET name = :n WHERE name = :old"),
            {"n": "Core Author 2", "old": "Core Author"},
        )
        conn.execute(
            text("DELETE FROM sa_orm_authors WHERE name = :n"),
            {"n": "Core Author 2"},
        )


def test_orm_crud_and_relationship(engine):
    with engine.connect() as conn:
        conn.execute(text("DROP TABLE IF EXISTS sa_orm_books"))
        conn.execute(text("DROP TABLE IF EXISTS sa_orm_authors"))

    Base.metadata.create_all(engine)

    with Session(engine) as session:
        author = Author(name="ORM Ada")
        session.add(author)
        session.flush()
        session.add(Book(title="Notes", author_id=author.id))
        session.flush()

        loaded = session.scalar(select(Author).where(Author.name == "ORM Ada"))
        assert loaded is not None
        assert loaded.name == "ORM Ada"
        # Relationship: discrete SELECT over HTTP
        assert len(loaded.books) == 1
        assert loaded.books[0].title == "Notes"

        loaded.name = "ORM Ada L."
        session.flush()
        session.delete(loaded.books[0])
        session.flush()
        session.delete(loaded)
        session.flush()

    with Session(engine) as session:
        assert session.scalar(select(Author).where(Author.name == "ORM Ada L.")) is None


def test_autocommit_session_no_interactive_txn(engine):
    """Multi-statement Session work is per-statement commit (HTTP limit)."""
    with engine.connect() as conn:
        conn.execute(text("DROP TABLE IF EXISTS sa_orm_books"))
        conn.execute(text("DROP TABLE IF EXISTS sa_orm_authors"))
    Base.metadata.create_all(engine)

    with Session(engine) as session:
        session.add(Author(name="Txn A"))
        session.flush()
        # A second insert is a separate HTTP round-trip / commit.
        session.add(Author(name="Txn B"))
        session.flush()

    with Session(engine) as session:
        names = sorted(session.scalars(select(Author.name)).all())
        assert names == ["Txn A", "Txn B"]


def test_dialect_url_and_version(engine):
    with engine.connect() as conn:
        ver = conn.execute(text("SELECT version()")).scalar()
        assert ver is not None
        assert "PostgreSQL" in ver
